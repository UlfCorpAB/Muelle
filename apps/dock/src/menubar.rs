//! Minimal macOS-style menu bar across the top of the screen.
//!
//! Hiding the Windows taskbar also hides its clock and status area; this bar
//! brings them back: the name of the app in front, the battery, a control
//! center button (opens the Windows quick settings: network, volume,
//! brightness) and the date and time (opens the notification center).
//!
//! Cost while idle: one timer that fires once a minute, on the minute, to
//! redraw the clock. Everything else is event-driven.
//!
//! With auto-hide on, the bar reserves no space and stays off screen. Resting
//! the pointer briefly at the top edge reveals it.
//!
//! Status items, right to left as on a Mac: clock, control center, search,
//! network, volume, battery, then Task View and Widgets, and at the far left
//! Caffeine (keeps the computer awake) and the work timer. Search, Task View
//! and Widgets appear only if the user has them on the Windows taskbar.
//! Network and volume changes arrive through separate notifications; nothing
//! polls.

use anyhow::Result;
#[path = "menubar/keyboard.rs"]
mod keyboard;
#[path = "menubar/timer.rs"]
mod timer;
#[path = "menubar/timer_strip.rs"]
mod timer_strip;
use muelle_config::{IslandMaterial, IslandStyle, Language};
use muelle_shell::{
    accessories::{Kind as AccessoryKind, Snapshot as AccessorySnapshot},
    appbar::{AppBar, Edge},
    caffeine, launcher,
    media_source::MediaSource,
    status::{self, AudioWatch, Network, NetworkWatch, Privacy, TaskbarButtons, Volume},
    system::{self, Battery},
    watch::RegistryWatch,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    UI::{
        Color,
        Composition::{
            AnimationIterationBehavior, CompositionAnimation, CompositionBatchTypes,
            CompositionBrush, CompositionObject, CompositionRoundedRectangleGeometry,
            CompositionScopedBatch, CompositionStretch, CompositionSurfaceBrush, Compositor,
            ContainerVisual, Desktop::DesktopWindowTarget, InsetClip, ScalarKeyFrameAnimation,
            ShapeVisual, SpriteVisual, VisualCollection,
        },
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime,
            SystemServices::MK_SHIFT, WinRT::Composition::ICompositorDesktopInterop,
        },
        UI::Input::KeyboardAndMouse::{
            GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        UI::WindowsAndMessaging::{
            CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, HHOOK,
            HWND_TOPMOST, IDC_ARROW, KillTimer, LoadCursorW, MA_NOACTIVATE, MSLLHOOKSTRUCT,
            PBT_POWERSETTINGCHANGE, PostMessageW, RegisterClassW, SWP_HIDEWINDOW, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SetCursor, SetTimer, SetWindowPos, SetWindowsHookExW,
            UnhookWindowsHookEx, WH_MOUSE_LL, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR,
            WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE,
            WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR,
            WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER, WM_XBUTTONDOWN, WNDCLASSW, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
    core::{HSTRING, Interface, h, w},
};
use windows_numerics::{Vector2, Vector3};

use crate::{
    accessories, app,
    appearance::{self, Material},
    bluetooth, edge_watch,
    gfx::{Gfx, Ink, LabelBrush, MediaSymbol},
    lyrics, mascot,
    media::{self, Control as MediaControl, Track},
    scene::Theme,
    strings, tray,
    usage::{
        self, ActiveProviders, Monitor as UsageMonitor, Provider, ProviderUsage, Snapshot, State,
    },
};

// Logical pixels.
const HEIGHT: f32 = 28.0;
const SIDE_MARGIN: f32 = 14.0;
const ITEM_GAP: f32 = 16.0;
/// Extra clickable room around an item.
const HIT_SLOP: f32 = 7.0;

const MEDIA_CHANGED: u32 = WM_APP + 28;
const TRAY_CHANGED: u32 = WM_APP + 52;
const TRAY_REGISTRY_CHANGED: u32 = WM_APP + 53;
const VOLUME_CAPTURE_LOST: u32 = WM_APP + 31;
const AUDIO_CHANGED: u32 = WM_APP + 32;
const AUDIO_TICK: u32 = WM_APP + 33;
const BLUETOOTH_CHANGED: u32 = WM_APP + 34;
const MUSIC_FOCUS_LOST: u32 = WM_APP + 35;
const VOLUME_TIMER: usize = 4;
/// Percent of volume for each notch of the wheel over the slider, and with Shift.
const VOLUME_STEP: i32 = 5;
const VOLUME_FINE_STEP: i32 = 1;
const PROGRESS_TIMER: usize = 5;
/// The next line of the lyrics.
const LYRICS_TIMER: usize = 10;
/// The system monitor's samples (issue #64): every 2 s while it shows, and
/// a first one soon after it appears.
const MONITOR_TIMER: usize = 6;
const MONITOR_EVERY_MS: u32 = 2_000;
const MONITOR_FIRST_MS: u32 = 500;
/// Its two lines per column, smaller than the bar's text so both fit.
const MONITOR_FONT: f32 = 10.0;
/// How far each line reaches past the middle of the bar, in logical pixels.
const MONITOR_TUCK: f32 = 1.0;
const MONITOR_COLUMN_GAP: f32 = 8.0;
/// The network lost this long is worth a word from the mascot; shorter
/// drops (Wi-Fi roaming, a router restarting) say nothing.
const NETWORK_TIMER: usize = 7;
const OFFLINE_GRACE: Duration = Duration::from_secs(8);
const ACCESSORIES_CHANGED: u32 = WM_APP + 30;

const CLOCK_TIMER: usize = 1;
const POINTER_TIMER: usize = 2;
const POINTER_CHECK_MS: u32 = 100;
const HIDE_ANIMATION_TIMER: usize = 3;
const REVEAL_MS: u32 = 180;
const HIDE_MS: u32 = 130;
/// An island panel growing out of the notch when clicked open, like the
/// iPhone's Dynamic Island. Run by the compositor: no redraws per frame.
const PANEL_POP_MS: u32 = 420;
/// The fade finishes early in the pop, so the content is solid while it
/// settles.
const PANEL_POP_FADE: f32 = 0.35;
/// How tall the panel starts, as a share of its own height.
const PANEL_POP_START_HEIGHT: f32 = 0.2;
/// With the notch style, the notch itself grows into the Music and AI Usage
/// panels and shrinks back, like the iPhone's Dynamic Island (`NotchShape`).
const NOTCH_OPEN_MS: u32 = 560;
const NOTCH_CLOSE_MS: u32 = 300;
/// The pointer wandering off an open panel: it waits this long for the
/// pointer to come back, then drifts shut slowly (`NOTCH_DRIFT_MS`), unlike
/// the brisk close of a click.
const LEAVE_GRACE_MS: u32 = 2_000;
const LEAVE_GRACE_TIMER: usize = 9;
const NOTCH_DRIFT_MS: u32 = 900;
/// Ends a notch closing: the panel then goes for real.
const PANEL_CLOSE_TIMER: usize = 8;

/// How the notch moves between itself and a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotchMotion {
    /// Clicked open: grows out with a little overshoot.
    Open,
    /// Clicked shut: settles back briskly.
    Close,
    /// Left alone: sinks back slowly, the height first, then the width.
    Drift,
}

impl NotchMotion {
    fn ms(self) -> u32 {
        match self {
            NotchMotion::Open => NOTCH_OPEN_MS,
            NotchMotion::Close => NOTCH_CLOSE_MS,
            NotchMotion::Drift => NOTCH_DRIFT_MS,
        }
    }
}
/// The bottom corners of a panel the notch has grown into: round, as the
/// iPhone's expanded Dynamic Island.
const NOTCH_PANEL_RADIUS: f32 = 30.0;
/// The player's layout, in logical pixels (see `draw_player`): the margin
/// on every side, the artwork's size, and where the timeline and controls
/// rows are centred below the artwork.
const PLAYER_MARGIN: f32 = 20.0;
const PLAYER_TOP: f32 = 18.0;
const PLAYER_ART: f32 = 60.0;
const PLAYER_TIMELINE: f32 = 22.0;
const PLAYER_CONTROLS: f32 = 62.0;
const PROGRESS_THICKNESS: f32 = 6.0;
/// Text longer than this scrolls in pieces no wider (logical pixels).
const MARQUEE_MAX: f32 = 1600.0;
/// Segoe Fluent Icons' "Speakers", for the output menu.
const OUTPUT_GLYPH: char = '\u{E7F5}';
/// The player's height, as the music panel's (`Look::panel_content_height`).
const PLAYER_HEIGHT: f32 = 174.0;
/// The lyrics under the controls (logical pixels): the room they add, the
/// part of it lines scroll in, the text and the gap between lines. A line
/// lights up a touch before it is sung, so it is bright when it is.
const LYRICS_HEIGHT: f32 = 190.0;
const LYRICS_VIEW: f32 = 146.0;
const LYRICS_FONT: f32 = 16.0;
const LYRICS_GAP: f32 = 9.0;
const LYRICS_DIM: f32 = 0.32;
const LYRICS_MOVE_MS: u32 = 420;
const LYRICS_LEAD_MS: i64 = 160;
const LYRICS_NUDGE_MS: i32 = 250;
/// The live line in the bar (logical pixels): its widest and narrowest
/// pill, the gap to the island, and how far lines slide as they change.
const LIVE_WIDTH: f32 = 340.0;
const LIVE_MIN_WIDTH: f32 = 130.0;
const LIVE_GAP: f32 = 4.0;
/// Its bottom corner towards the notch.
const LIVE_CORNER: f32 = 5.0;
const LIVE_PADDING: f32 = 12.0;
const LIVE_SLIDE: f32 = 9.0;
const LIVE_MOVE_MS: u32 = 260;
/// Its button that puts it away behind the island, and the microphone
/// that then comes out from there and brings it back.
const LIVE_BUTTON: f32 = 28.0;
const LIVE_HOVER_MS: u32 = 160;
const LIVE_TUCK_MS: u32 = 520;
/// The microphone's tab: how much shows beside the island, and how much
/// stays behind it.
const LIVE_MIC: f32 = 30.0;
const LIVE_MIC_OVERLAP: f32 = 44.0;
const LIVE_MIC_OUT_MS: u32 = 340;
const LIVE_MIC_IN_MS: u32 = 220;
/// The player's small movements (see `PlayerMotion`), in milliseconds, and
/// how far (logical pixels) a player slides when switching apps.
const PLAY_MORPH_MS: u32 = 280;
const BUMP_MS: u32 = 320;
const WAVE_SETTLE_MS: u32 = 320;
const SLIDE_OUT_MS: u32 = 140;
const SLIDE_IN_MS: u32 = 240;
const SLIDE_DISTANCE: f32 = 28.0;
const DOT_SLIP_MS: u32 = 260;
/// The pointer's row in the output menu: a soft wash, as macOS menus have.
const OUTPUT_HOVER_FADE_MS: u32 = 90;
/// The artist's underline fading in under the pointer, and out.
const ARTIST_HOVER_MS: u32 = 120;
/// The artist's text, and its underline, against the title's full ink.
const ARTIST_OPACITY: f32 = 0.55;
/// The output menu under the player (logical pixels): its gap below the
/// player, width, corner radius, padding, row height, the separator above
/// Sound settings, and how long it takes to grow in.
const OUTPUT_MENU_GAP: f32 = 8.0;
const OUTPUT_MENU_WIDTH: f32 = 260.0;
const OUTPUT_MENU_RADIUS: f32 = 16.0;
const OUTPUT_MENU_PADDING: f32 = 6.0;
const OUTPUT_MENU_ROW: f32 = 32.0;
const OUTPUT_MENU_SEPARATOR: f32 = 9.0;
const OUTPUT_MENU_OPEN_MS: u32 = 180;

/// The output menu's height for `outputs` rows, Sound settings included.
fn output_menu_height(outputs: usize) -> f32 {
    let separator = if outputs > 0 {
        OUTPUT_MENU_SEPARATOR
    } else {
        0.0
    };
    2.0 * OUTPUT_MENU_PADDING + (outputs + 1) as f32 * OUTPUT_MENU_ROW + separator
}
// Recovery only; normal completion comes from the compositor, not this timer.
const HIDE_FALLBACK_MS: u32 = HIDE_MS + 250;
const HIDE_ANIMATION_DONE: u32 = WM_APP + 29;
const ISLAND_SINGLE_WIDTH: f32 = 145.0;
const ISLAND_EXPANDED_WIDTH: f32 = 440.0;
const ISLAND_ROW_HEIGHT: f32 = 118.0;
const BUBBLE_VERTICAL_INSET: f32 = 2.5;
const BUBBLE_MUSIC_WIDTH: f32 = 164.0;
const BUBBLE_PROVIDER_WIDTH: f32 = 62.0;
const BUBBLE_USAGE_PADDING: f32 = 16.0;
const PANEL_GAP: f32 = 5.0;
/// What a button says once the pointer has rested on it.
const TIP_HEIGHT: f32 = 24.0;
const TIP_PADDING: f32 = 10.0;
const TIP_FONT: f32 = 12.0;
const TIP_AFTER_MS: u32 = 450;
const TIP_FADE_MS: u32 = 140;
const PANEL_RADIUS: f32 = 18.0;
const PANEL_SHADOW_MARGIN: f32 = 20.0;
const WM_POWERBROADCAST: u32 = 0x0218;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// AppBar notifications need a message id; the bar ignores them.
const APPBAR_CALLBACK: u32 = WM_APP + 20;
/// Posted by the network watch; audio uses its own coalesced notification.
const STATUS_CHANGED: u32 = WM_APP + 21;
/// Posted by the bar to itself to update from the message loop.
const TICK: u32 = WM_APP + 22;
const USAGE_CHANGED: u32 = WM_APP + 23;
const DISMISS_ISLAND: u32 = WM_APP + 24;
/// Privacy activity or the user's taskbar preferences changed.
const REGISTRY_CHANGED: u32 = WM_APP + 25;
/// `wParam` of WM_SETTINGCHANGE when the work area changes, which every
/// AppBar reservation (the dock's, this bar's) causes.
const SPI_SETWORKAREA: usize = 0x002F;
/// A `TICK` is already posted.
static TICK_PENDING: AtomicBool = AtomicBool::new(false);
static AUDIO_TICK_PENDING: AtomicBool = AtomicBool::new(false);
/// Where a bar's window takes the pointer and where its popup's hook sees a
/// click as inside, in screen pixels. Each bar (one per display) has its own.
#[derive(Clone, Copy, Default)]
struct HitZones {
    bar_top: i32,
    bar_bottom: i32,
    /// The island, from left to right.
    triggers: (i32, i32),
    /// The popup under it, with its bottom edge.
    panel: (i32, i32),
    panel_bottom: i32,
    /// The speaker icon while its volume slider is open, else empty.
    speaker: (i32, i32),
    /// The work timer while it is open, else empty.
    timer: (i32, i32),
}

impl HitZones {
    /// Whether a click at `point` stays with the open popup.
    fn keeps(&self, point: POINT) -> bool {
        let within = |(left, right): (i32, i32)| point.x >= left && point.x < right;
        let in_bar = point.y >= self.bar_top && point.y < self.bar_bottom;
        let in_panel = point.y >= self.bar_bottom && point.y < self.panel_bottom;
        (in_bar && (within(self.triggers) || within(self.speaker) || within(self.timer)))
            || (in_panel && within(self.panel))
    }

    /// Whether the window lets the pointer through at `(x, y)`: below the
    /// bar, beside or under its popup.
    fn passes(&self, x: i32, y: i32) -> bool {
        y >= self.bar_bottom && (y >= self.panel_bottom || x < self.panel.0 || x >= self.panel.1)
    }
}

static HIT_ZONES: std::sync::Mutex<Vec<(isize, HitZones)>> = std::sync::Mutex::new(Vec::new());

fn hit_zones(window: isize) -> HitZones {
    HIT_ZONES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(id, _)| *id == window)
        .map_or_else(HitZones::default, |(_, zones)| *zones)
}

fn set_hit_zones(window: isize, zones: Option<HitZones>) {
    let mut all = HIT_ZONES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    all.retain(|(id, _)| *id != window);
    all.extend(zones.map(|zones| (window, zones)));
}

/// The bar window's hit test: through its transparent area, else as usual.
fn hit_test(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l.0 & 0xFFFF) as i16 as i32;
    let y = (l.0 >> 16) as i16 as i32;
    if hit_zones(hwnd.0 as isize).passes(x, y) {
        return LRESULT(-1);
    }
    // SAFETY: Default hit testing for the bar and the island.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
/// The hook exists only while the island is expanded.
static ISLAND_HOOK_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Segoe Fluent Icons code points.
pub(crate) mod glyph {
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const SEARCH: char = '\u{E721}';
    pub const TASK_VIEW: char = '\u{E7C4}';
    pub const WIDGETS: char = '\u{F246}';
    /// The taskbar's "show hidden icons" arrow.
    pub const HIDDEN_ICONS: char = '\u{E70E}';
    pub const MICROPHONE: char = '\u{E720}';
    pub const CAMERA: char = '\u{E722}';
    pub const MOUSE: char = '\u{E962}';
    pub const HEADSET: char = '\u{E95B}';
    pub const BLUETOOTH: char = '\u{E702}';
    /// The bell of the Windows 11 notification center ("Ringer").
    pub const NOTIFICATIONS: char = '\u{EA8F}';
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    AccessoryIndicator,
    QuickSettings,
    /// Keeps the computer awake, or no longer.
    Caffeine,
    /// The work timer, or one of its buttons.
    Timer(timer::Press),
    Notifications,
    /// The clock: the user's own target, or the notification center.
    Clock,
    /// The battery: power settings.
    Power,
    /// The Wi-Fi, Ethernet or offline icon: the list of networks.
    Network,
    Sound,
    Search,
    TaskView,
    Widgets,
    HiddenIcons,
    TrayIcon(u64),
    InputLanguage,
    Microphone,
    Camera,
    Bluetooth,
    /// The system monitor: Task Manager, which lists what uses each.
    SystemMonitor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuBarWidgets {
    pub island_style: IslandStyle,
    /// What the notch grows into: black or frosted glass.
    pub island_material: IslandMaterial,
    /// The dark notch in pure black (`Config::menu_bar_oled_notch`).
    pub oled_notch: bool,
    /// Synced lyrics in the player (`Config::player_lyrics`).
    pub player_lyrics: bool,
    /// The line being sung, in the bar (`Config::menu_bar_lyrics`).
    pub live_lyrics: bool,
    /// The work timer at all times (`Config::menu_bar_timer`), not only while
    /// it is under way.
    pub work_timer: bool,
    /// The notification bell at the right end (`Config::menu_bar_notifications`).
    pub notifications: bool,
    /// CPU, memory and network speed (`Config::menu_bar_system_monitor`).
    pub system_monitor: bool,
}

impl MenuBarWidgets {
    fn wants_lyrics(self) -> bool {
        self.player_lyrics || self.live_lyrics
    }
}

impl Default for MenuBarWidgets {
    fn default() -> Self {
        Self {
            island_style: IslandStyle::Notch,
            island_material: IslandMaterial::Black,
            oled_notch: true,
            player_lyrics: false,
            live_lyrics: false,
            work_timer: true,
            notifications: false,
            system_monitor: false,
        }
    }
}

/// Network, volume and taskbar buttons, read only when Windows reports a change.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Status {
    bluetooth_on: bool,
    network: Network,
    volume: Option<Volume>,
    buttons: TaskbarButtons,
    privacy: Privacy,
    battery_percentage: bool,
}

/// What the bar was last drawn for.
#[derive(Clone, PartialEq)]
struct Look {
    tray: tray::Snapshot,
    accessories: [Option<AccessoryReading>; 2],
    /// The system monitor's lines (see `MenuBar::monitor_lines`) while on.
    monitor: Option<[String; 4]>,
    language: Language,
    screen: RECT,
    scale: f32,
    /// The theme's material; `light` and `glass` are its other two halves
    /// (see `appearance::Look`).
    material: Material,
    light: bool,
    /// See `system::transparency_enabled`.
    glass: bool,
    /// See `appearance::Look::transparency`.
    transparency: u8,
    app_name: String,
    /// The app in front is on another display: its name shows dimmed here,
    /// as macOS does on the menu bars of the other displays.
    dim_app: bool,
    clock: String,
    /// The input language indicator, when more than one is installed.
    input: Option<String>,
    battery: Option<Battery>,
    status: Status,
    widgets: MenuBarWidgets,
    usage: Snapshot,
    usage_enabled: bool,
    active_providers: ActiveProviders,
    panel: Option<Island>,
    usage_refreshing: bool,
    track: Option<Track>,
    lyrics: lyrics::State,
    /// The live line is behind the island (`lyrics::tucked`).
    lyrics_tucked: bool,
    /// Caffeine is on.
    awake: bool,
    /// What the work timer shows on this bar.
    timer: timer_strip::Face,
    /// The player's output menu while open: each output's name and
    /// whether sound plays there now.
    outputs: Option<Vec<(String, bool)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AccessoryReading {
    kind: AccessoryKind,
    percent: Option<u8>,
}

// Compare only visible readings: unrelated names/devices do not redraw the bar.
fn accessory_readings(snapshot: &AccessorySnapshot) -> [Option<AccessoryReading>; 2] {
    snapshot.compact().map(|device| {
        device.map(|device| AccessoryReading {
            kind: device.kind,
            percent: device.percent,
        })
    })
}

impl Look {
    fn popup_theme(&self) -> Theme {
        Theme::for_popup_look(appearance::Look {
            material: self.material,
            light: self.light,
            glass: self.glass,
            transparency: self.transparency,
        })
    }
    fn player_lyrics_shown(&self) -> bool {
        self.widgets.player_lyrics && self.lyrics.shown()
    }

    fn panel_content_height(&self) -> f32 {
        match self.panel {
            // Even margins: as much under the controls as above the artwork.
            Some(Island::Music) if self.player_lyrics_shown() => PLAYER_HEIGHT + LYRICS_HEIGHT,
            Some(Island::Music) => PLAYER_HEIGHT,
            Some(Island::Volume) => 180.0,
            Some(Island::Usage) => {
                74.0 + Provider::ALL
                    .into_iter()
                    .filter(|provider| self.active_providers.has(*provider))
                    .map(|provider| usage_row_height(self.usage.get(provider)))
                    .sum::<f32>()
            }
            None => 0.0,
        }
    }

    /// How far below the bar the open panel reaches, with the output menu
    /// hanging under the player when it is open.
    fn panel_extent(&self) -> f32 {
        let menu = match (&self.outputs, self.panel) {
            (Some(rows), Some(Island::Music)) => OUTPUT_MENU_GAP + output_menu_height(rows.len()),
            _ => 0.0,
        };
        self.panel_height() + menu
    }

    fn panel_height(&self) -> f32 {
        let natural = self.panel_content_height();
        if self.panel == Some(Island::Usage) {
            let available = (self.screen.bottom - self.screen.top) as f32 / self.scale
                - HEIGHT
                - PANEL_GAP
                - PANEL_SHADOW_MARGIN;
            natural.min(available.max(0.0))
        } else {
            natural
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Island {
    Music,
    Usage,
    /// The volume slider under the speaker icon (issue #55): not opened
    /// from the island, so it has no trigger there.
    Volume,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Span {
    left: f32,
    right: f32,
}

impl Span {
    fn width(self) -> f32 {
        self.right - self.left
    }
    fn fraction(self, x: f32) -> Option<f64> {
        (x.is_finite() && self.width() > 0.0)
            .then(|| f64::from(((x - self.left) / self.width()).clamp(0.0, 1.0)))
    }
}

struct SeekGesture {
    span: Span,
    track: Track,
    fraction: f64,
    pending: Option<(u64, Instant)>,
}

impl SeekGesture {
    fn settled(&self, current: Option<&Track>, result: Option<bool>, now: Instant) -> bool {
        match result {
            None => false,
            Some(false) => true,
            Some(true) => self
                .track
                .timeline
                .zip(current.and_then(|track| track.timeline))
                .is_some_and(|(target, actual)| {
                    target
                        .preview(self.fraction)
                        .position_at(now)
                        .abs_diff(actual.position_at(now))
                        <= Duration::from_secs(3)
                }),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct VolumeTrack {
    center_x: f32,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Copy)]
enum IslandAction {
    Toggle(Island),
    Media(MediaControl),
    Player(u64),
    /// The player's artwork and title (and artist, but for Spotify): the app
    /// it plays in.
    OpenPlaying,
    /// The artist, when Spotify plays: their page there.
    OpenArtist,
    Volume(VolumeTrack),
    Seek(Span),
    Mute,
    Refresh,
    ScrollUsage(i8),
    /// The player's output button: opens or closes its menu.
    Output,
    /// Shows the lyrics later, by this many milliseconds.
    NudgeLyrics(i32),
    /// Puts the live line away behind the island, or brings it back.
    TuckLyrics(bool),
    /// A row of the output menu (`u8::MAX`: Sound settings).
    ChooseOutput(u8),
}

#[derive(Clone, Copy)]
struct IslandHit {
    bounds: (f32, f32, f32, f32),
    action: IslandAction,
}

/// A retained, clipped body. Wheel/arrow input only changes its transform and
/// arrow opacity; no quota queries or redraws.
struct UsageViewport {
    content: ContainerVisual,
    maximum: f32,
    scale: f32,
    bounds: (f32, f32, f32, f32),
    up: SpriteVisual,
    down: SpriteVisual,
}

/// The player's artist when it opens their page: its underline and where
/// the pointer lights it.
struct ArtistLink {
    underline: SpriteVisual,
    hit: IslandHit,
}

/// What a click on the player opens: the app playing, or the artist's page.
pub struct PlayingClick {
    pub source: MediaSource,
    pub title: String,
    /// The artist, when they were clicked and have a page to open.
    pub artist: Option<String>,
}

impl IslandHit {
    fn at(&self, x: f32, y: f32) -> bool {
        let (left, top, right, bottom) = self.bounds;
        x >= left && x < right && y >= top && y < bottom
    }
}

struct ExitAnimation {
    batch: CompositionScopedBatch,
    completed: i64,
}

/// Only these retained visuals move during a volume gesture. Album artwork,
/// track labels and the rest of the menu bar keep their existing visual tree.
struct VolumeControls {
    fill: CompositionRoundedRectangleGeometry,
    value: SpriteVisual,
    geometry: IslandGeometry,
    height: f32,
    position_percent: Option<u8>,
    label_percent: u8,
}

/// Only the progress fill and time labels change while the popup is open.
struct ProgressControls {
    fill: CompositionRoundedRectangleGeometry,
    elapsed: SpriteVisual,
    total: SpriteVisual,
    geometry: IslandGeometry,
    width: f32,
    elapsed_seconds: Option<u64>,
    /// Seconds left, shown as "−0:15" at the right end.
    total_seconds: Option<u64>,
    /// The row's centre, the bar's thickness, and where the time left ends.
    row: f32,
    thickness: f32,
    right_edge: f32,
}

impl ProgressControls {
    fn paint(&mut self, gfx: &Gfx, timeline: media::Timeline, now: Instant) -> Result<()> {
        let position = timeline.position_at(now);
        let filled = (self.width
            * (position.as_secs_f64() / timeline.duration.as_secs_f64()) as f32)
            .clamp(0.0, self.width);
        let round = self.thickness / 2.0;
        self.fill.SetSize(Vector2::new(filled, self.thickness))?;
        self.fill
            .SetCornerRadius(Vector2::new(round.min(filled / 2.0), round))?;
        let left = timeline
            .duration
            .as_secs()
            .saturating_sub(position.as_secs());
        for (visual, cached, seconds, right) in [
            (
                &self.elapsed,
                &mut self.elapsed_seconds,
                position.as_secs(),
                false,
            ),
            (&self.total, &mut self.total_seconds, left, true),
        ] {
            if *cached == Some(seconds) {
                continue;
            }
            let text = if right {
                format!("\u{2212}{}", media_time(seconds))
            } else {
                media_time(seconds)
            };
            let label =
                gfx.text_brush_sized(&text, self.geometry.scale, 11.0, false, self.geometry.ink())?;
            visual.SetBrush(&label.brush.cast::<CompositionBrush>()?)?;
            visual.SetSize(Vector2::new(label.width, label.height))?;
            if right {
                visual.SetOffset(Vector3::new(
                    (self.right_edge - label.width).round(),
                    (self.row - label.height / 2.0).round(),
                    0.0,
                ))?;
            }
            *cached = Some(seconds);
        }
        Ok(())
    }
}

impl VolumeControls {
    fn move_to(&mut self, percent: u8) -> Result<()> {
        if self.position_percent == Some(percent) {
            return Ok(());
        }
        let px = |v| self.geometry.px(v);
        let filled = self.height * f32::from(percent) / 100.0;
        self.fill.SetSize(Vector2::new(px(4.0), filled))?;
        self.fill
            .SetOffset(Vector2::new(0.0, self.height - filled))?;
        self.fill
            .SetCornerRadius(Vector2::new(px(2.0), px(2.0).min(filled / 2.0)))?;
        self.position_percent = Some(percent);
        Ok(())
    }

    fn paint(&mut self, gfx: &Gfx, percent: u8) -> Result<()> {
        self.move_to(percent)?;
        if self.label_percent != percent {
            let label = gfx.text_brush_sized(
                &format!("{percent}%"),
                self.geometry.scale,
                10.5,
                false,
                self.geometry.ink(),
            )?;
            self.value
                .SetBrush(&label.brush.cast::<CompositionBrush>()?)?;
            self.value
                .SetSize(Vector2::new(label.width, label.height))?;
            self.value.SetOffset(Vector3::new(
                (self.geometry.width - label.width) / 2.0,
                self.geometry.px(12.0),
                0.0,
            ))?;
            self.label_percent = percent;
        }
        Ok(())
    }
}

impl Drop for ExitAnimation {
    fn drop(&mut self) {
        let _ = self.batch.RemoveCompleted(self.completed);
    }
}

pub struct MenuBar {
    bluetooth: Option<bluetooth::Monitor>,
    /// In the bar row, where the pointer keeps the volume slider open: the
    /// speaker and the width of the slider under it. Empty while closed.
    volume_row_span: Span,
    accessories: Option<accessories::Monitor>,
    accessories_enabled: bool,
    accessory_retry_at: Instant,
    /// The system monitor's counters, only while it samples (issue #64).
    monitor: Option<muelle_shell::monitor::Sampler>,
    monitor_reading: muelle_shell::monitor::Reading,
    /// Widest each monitor column has been at this scale: digits changing
    /// width must not shift the rest of the bar every two seconds.
    monitor_widths: (f32, [f32; 2]),
    hwnd: HWND,
    _target: DesktopWindowTarget,
    /// Stable parent: content refreshes must not restart reveal animations.
    surface: ContainerVisual,
    appbar: Option<AppBar>,
    app_name: String,
    look: Option<Look>,
    tray: Option<tray::Watch>,
    tray_registry: Option<RegistryWatch>,
    /// Clickable spans, in window pixels.
    zones: Vec<(f32, f32, Action)>,
    visible: bool,
    /// Whether the bar hides now, until the pointer reaches the top edge:
    /// always with "Automatically hide", and with "Intelligent" while the
    /// window in front reaches under it (`covered`).
    auto_hide: bool,
    /// The user's choice of hiding (`Config::menu_bar_auto_hide`).
    hide_setting: bool,
    /// Intelligent hiding (`Config::menu_bar_smart_hide`, issue #61): like
    /// the dock's, the bar hides only while the window in front reaches
    /// under it. It reserves no strip of the screen then, or each switch
    /// would resize every maximized window.
    smart: bool,
    /// The window in front reaches under the bar (see `set_covered`).
    covered: bool,
    /// With auto-hide on: the pointer is at the top edge, so the bar shows.
    revealed: bool,
    hide_until: Option<Instant>,
    animation_epoch: usize,
    exit_animation: Option<ExitAnimation>,
    /// A click just opened an island panel: the next build animates it out
    /// of the notch. Other rebuilds (content updates) show it as it is.
    panel_pop: bool,
    /// The panel popping open and since when. A rebuild while it pops (new
    /// track details, artwork) picks the animation up where it was, rather
    /// than showing the panel at once.
    panel_popping: Option<(Island, Instant)>,
    /// The notch shrinking back since then, and how; the panel stays until
    /// it ends.
    panel_closing: Option<(Instant, NotchMotion)>,
    /// The pointer has left the open panel and `LEAVE_GRACE_TIMER` runs.
    leave_grace: bool,
    /// The open panel's notch shape from the last build, to close it.
    morph: Option<Morph>,
    /// Over the open player's artwork and title, where the wheel switches
    /// between apps playing (left, top, right, bottom in window pixels).
    player_switch_area: Option<(f32, f32, f32, f32)>,
    /// The volume slider's whole pill while open, where the wheel changes
    /// the volume, as above.
    volume_area: Option<(f32, f32, f32, f32)>,
    /// What the wheel has turned short of a whole percent (`wheel_percent`).
    volume_wheel: i32,
    player_motion: PlayerMotion,
    /// The player's output menu while open (the outputs it offers), and
    /// when it opened, to carry its entrance across a rebuild.
    output_menu: Option<Vec<muelle_shell::audio_outputs::Output>>,
    output_menu_opened: Option<Instant>,
    output_hover: Option<OutputHover>,
    /// Where the full bar goes on screen.
    bounds: RECT,
    status: Status,
    widgets: MenuBarWidgets,
    /// What the clock opens (`Config::menu_bar_clock_target`). Not drawn, so
    /// it lives outside `widgets` and changing it redraws nothing.
    clock_target: Option<String>,
    usage: Option<UsageMonitor>,
    /// Where each provider sits in the closed island, as screen x.
    usage_anchors: Vec<(Provider, i32)>,
    /// A moment for the crab, waiting for the dock (see `take_cue`).
    cue: Option<(mascot::Act, i32)>,
    /// Whether the network was up at the last reading (`None` before the
    /// first), since when it is down, and whether that was told.
    online: Option<bool>,
    offline_since: Option<Instant>,
    offline_told: bool,
    media: Option<media::Watch>,
    /// "Show what is playing": off, nothing listens to media sessions.
    media_enabled: bool,
    cover: Option<(
        Option<Arc<muelle_shell::icons::IconImage>>,
        CompositionSurfaceBrush,
    )>,
    volume_drag: Option<VolumeTrack>,
    seek_gesture: Option<SeekGesture>,
    suppress_seek_release: bool,
    pending_volume: Option<u8>,
    volume_target: Option<u8>,
    volume_controls: Option<VolumeControls>,
    progress_controls: Option<ProgressControls>,
    progress_timer: bool,
    /// Looks up lyrics while the setting is on (the primary bar only).
    lyrics: Option<lyrics::Watch>,
    lyrics_view: Option<LyricsView>,
    /// The lines' pictures, kept from draw to draw.
    lyrics_labels: Option<LyricsLabels>,
    lyrics_timer: bool,
    live_line: Option<LiveLine>,
    /// The live line set off behind the island, or back, then.
    live_tuck: Option<Instant>,
    live_hover: bool,
    /// The words under a button, while the pointer is on it (`hover_tip`).
    tip: Option<ContainerVisual>,
    tip_over: bool,
    /// The work timer is open on this bar: to set it, or for its buttons.
    timer_open: bool,
    timer: timer::TimerView,
    /// The player's artist, a link to their page, underlined under the pointer.
    artist_link: Option<ArtistLink>,
    artist_hover: bool,
    /// Where the live line is in the bar, if it shows.
    live_span: Span,
    usage_scroll: f32,
    usage_viewport: Option<UsageViewport>,
    suppress_volume_release: bool,
    panel: Option<Island>,
    visual_height: i32,
    triggers_span: Span,
    panel_span: Span,
    /// The widest free stretch of the bar, where the mascot can walk (see
    /// `walkway`), in window pixels; empty when there is too little.
    walk_span: Span,
    island_hits: Vec<IslandHit>,
    outside_click_hook: Option<HHOOK>,
    keyboard: Option<keyboard::MusicKeyboard>,
    /// Held for their callbacks; dropping them unsubscribes.
    _network: Option<NetworkWatch>,
    /// Hears when apps start or stop using the microphone or camera.
    privacy_watch: Option<RegistryWatch>,
    /// Windows' taskbar preferences, including the battery percentage.
    settings_watch: Option<RegistryWatch>,
    /// Search uses its own Windows preference key.
    search_watch: Option<RegistryWatch>,
    /// Energy saver on or off arrives as `WM_POWERBROADCAST`; glass follows.
    _saver_watch: Option<muelle_shell::power::SaverWatch>,
    audio: Option<AudioWatch>,
    /// Set on a copy of the bar for another display (see `create_mirror`):
    /// it draws what the primary bar reads and reads nothing itself.
    mirror: Option<Mirror>,
    /// The copies on the other displays, kept in step by `apply_look`.
    mirrors: Vec<MenuBar>,
    /// The display of the window in front, when known: the app name is
    /// dimmed on the bars of the other displays.
    active_display: Option<RECT>,
}

/// What a copy of the bar on another display needs of its own.
struct Mirror {
    /// The display it is on, as its screen rectangle.
    display: RECT,
    /// What it last drew, from the primary bar's look: redrawn as is when
    /// it shows again, without reading anything.
    source: Option<Look>,
}

/// What reaches a copy of the bar on another display (see `mirror_proc`).
pub enum MirrorEvent {
    /// Button down: a seek or volume drag may start.
    Press(f32, f32),
    /// Button up: ends a drag, or else is a click.
    Release(f32, f32),
    Context(f32, f32),
    /// The mouse capture was lost during a drag.
    CaptureLost,
    PointerMoved(f32, f32),
    CheckPointer,
    FinishHide(Option<usize>),
    FinishPanelClose,
    LeaveGraceOver,
    /// The wheel: where on screen, how far, and whether Shift was held.
    Scroll(POINT, i16, bool),
    VolumeFlush,
    ProgressTick,
    LyricsTick,
    Dismiss,
}

/// The window of a copy of the bar on another display: the bar's gestures,
/// popups and hiding, as on the primary bar. No keyboard: the music popup's
/// Space shortcut is the primary bar's.
unsafe extern "system" fn mirror_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16) as i16 as f32);
    let event = match msg {
        WM_CLOSE => MirrorEvent::Dismiss,
        // As in `bar_proc`.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            launcher::note_menu_bar_press();
            let (x, y) = at();
            MirrorEvent::Press(x, y)
        }
        WM_LBUTTONUP => {
            let (x, y) = at();
            MirrorEvent::Release(x, y)
        }
        WM_RBUTTONUP => {
            let (x, y) = at();
            MirrorEvent::Context(x, y)
        }
        WM_MOUSEMOVE => {
            let (x, y) = at();
            MirrorEvent::PointerMoved(x, y)
        }
        WM_MOUSELEAVE => MirrorEvent::CheckPointer,
        WM_MOUSEWHEEL => {
            let point = POINT {
                x: (l.0 & 0xFFFF) as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            if app::menu_bar_mirror_event(
                hwnd,
                MirrorEvent::Scroll(point, (w.0 >> 16) as u16 as i16, wheel_with_shift(w)),
            ) {
                return LRESULT(0);
            }
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        WM_TIMER if w.0 == POINTER_TIMER => MirrorEvent::CheckPointer,
        WM_TIMER if w.0 == HIDE_ANIMATION_TIMER => MirrorEvent::FinishHide(None),
        WM_TIMER if w.0 == PANEL_CLOSE_TIMER => MirrorEvent::FinishPanelClose,
        WM_TIMER if w.0 == LEAVE_GRACE_TIMER => MirrorEvent::LeaveGraceOver,
        WM_TIMER if w.0 == VOLUME_TIMER => MirrorEvent::VolumeFlush,
        WM_TIMER if w.0 == PROGRESS_TIMER => MirrorEvent::ProgressTick,
        WM_TIMER if w.0 == LYRICS_TIMER => MirrorEvent::LyricsTick,
        HIDE_ANIMATION_DONE => MirrorEvent::FinishHide(Some(w.0)),
        DISMISS_ISLAND => MirrorEvent::Dismiss,
        WM_CAPTURECHANGED => {
            // Avoid reentering the app borrow inside Set/ReleaseCapture.
            unsafe {
                let _ = PostMessageW(Some(hwnd), VOLUME_CAPTURE_LOST, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        // A delayed notification must not cancel a newer drag.
        VOLUME_CAPTURE_LOST if unsafe { GetCapture() } != hwnd => MirrorEvent::CaptureLost,
        WM_NCHITTEST => return hit_test(hwnd, msg, w, l),
        WM_SETCURSOR => {
            // SAFETY: Keep the standard arrow throughout the bar.
            if let Ok(arrow) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                unsafe { SetCursor(Some(arrow)) };
                return LRESULT(1);
            }
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        // SAFETY: Standard forwarding of unhandled messages.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    };
    app::menu_bar_mirror_event(hwnd, event);
    LRESULT(0)
}

/// Whether Shift was held as the wheel turned (`MK_SHIFT` in its message).
fn wheel_with_shift(w: WPARAM) -> bool {
    w.0 & MK_SHIFT.0 as usize != 0
}

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            // Alt+F4 closes the focused popup, never the persistent bar window.
            app::menu_bar_dismiss_island();
            return LRESULT(0);
        }
        // Its style alone does not keep a press from taking the keyboard of
        // another window of ours: the control center would close under it.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_KEYDOWN => {
            app::menu_bar_music_key(w.0 as u16, l.0 as usize & (1 << 30) != 0);
            return LRESULT(0);
        }
        WM_CHAR if w.0 == 0x20 || w.0 == 0x1b => return LRESULT(0),
        WM_ACTIVATE if w.0 & 0xffff == 0 => {
            // Activation messages can arrive inside our own focus changes.
            // Defer the app borrow until SetForegroundWindow has returned.
            unsafe {
                let _ = PostMessageW(Some(hwnd), MUSIC_FOCUS_LOST, WPARAM(0), LPARAM(0));
            }
        }
        MUSIC_FOCUS_LOST => app::menu_bar_music_focus_lost(),
        TRAY_CHANGED => app::menu_bar_tray_changed(false),
        TRAY_REGISTRY_CHANGED => app::menu_bar_tray_changed(true),
        WM_RBUTTONUP => {
            app::menu_bar_context((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16) as i16 as f32)
        }
        WM_LBUTTONDOWN => {
            launcher::note_menu_bar_press();
            app::menu_bar_slider_press((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16) as i16 as f32);
        }
        WM_LBUTTONUP => {
            let x = (l.0 & 0xFFFF) as i16;
            let y = (l.0 >> 16) as i16;
            if !app::menu_bar_slider_release(Some((f32::from(x), f32::from(y)))) {
                app::menu_bar_clicked(f32::from(x), f32::from(y));
            }
        }
        WM_MOUSEMOVE => {
            let x = (l.0 & 0xFFFF) as i16;
            let y = (l.0 >> 16) as i16;
            app::menu_bar_pointer_moved(f32::from(x), f32::from(y));
        }
        WM_MOUSELEAVE => app::menu_bar_check_pointer(),
        WM_MOUSEWHEEL => {
            let delta = (w.0 >> 16) as u16 as i16;
            let point = POINT {
                x: (l.0 & 0xFFFF) as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            if app::menu_bar_scrolled(point, delta, wheel_with_shift(w)) {
                return LRESULT(0);
            }
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        WM_TIMER if w.0 == POINTER_TIMER => app::menu_bar_check_pointer(),
        WM_TIMER if w.0 == VOLUME_TIMER => app::menu_bar_volume_flush(),
        WM_TIMER if w.0 == PROGRESS_TIMER => app::menu_bar_progress_tick(),
        WM_TIMER if w.0 == LYRICS_TIMER => app::menu_bar_lyrics_tick(),
        WM_TIMER if w.0 == MONITOR_TIMER => app::menu_bar_monitor_tick(),
        WM_CAPTURECHANGED => {
            // Avoid reentering the app borrow inside Set/ReleaseCapture.
            unsafe {
                let _ = PostMessageW(Some(hwnd), VOLUME_CAPTURE_LOST, WPARAM(0), LPARAM(0));
            }
        }
        VOLUME_CAPTURE_LOST => {
            // A delayed notification must not cancel a newer drag.
            if unsafe { GetCapture() } != hwnd {
                app::menu_bar_slider_release(None);
            }
        }
        WM_TIMER if w.0 == HIDE_ANIMATION_TIMER => app::menu_bar_finish_hide(None),
        WM_TIMER if w.0 == PANEL_CLOSE_TIMER => app::menu_bar_finish_panel_close(),
        WM_TIMER if w.0 == LEAVE_GRACE_TIMER => app::menu_bar_leave_grace_over(),
        HIDE_ANIMATION_DONE => app::menu_bar_finish_hide(Some(w.0)),
        DISMISS_ISLAND => app::menu_bar_dismiss_island(),
        REGISTRY_CHANGED => app::menu_bar_registry_changed(),
        ACCESSORIES_CHANGED => app::menu_bar_accessories_changed(),
        MEDIA_CHANGED => app::menu_bar_media_changed(),
        BLUETOOTH_CHANGED => app::menu_bar_bluetooth_changed(),
        AUDIO_CHANGED => {
            if !AUDIO_TICK_PENDING.swap(true, Ordering::Relaxed) {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), AUDIO_TICK, WPARAM(0), LPARAM(0));
                }
            }
        }
        AUDIO_TICK => {
            AUDIO_TICK_PENDING.store(false, Ordering::Relaxed);
            app::menu_bar_audio_changed();
        }
        WM_SETCURSOR => {
            // SAFETY: Keep the standard arrow throughout the bar and popups.
            if let Ok(arrow) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                unsafe { SetCursor(Some(arrow)) };
                return LRESULT(1);
            }
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        WM_NCHITTEST => return hit_test(hwnd, msg, w, l),
        // The minute changed, the charger was plugged or unplugged, the
        // network or volume changed, or a Windows setting (taskbar buttons).
        // Nothing the bar shows depends on the work area.
        WM_SETTINGCHANGE if w.0 == SPI_SETWORKAREA => {}
        // Some of these are sent while the dock is busy reserving space, and
        // updating then was dropped. From the message loop the dock is never
        // busy, and a burst of them makes a single update.
        // WM_TIMECHANGE: the clock or time zone was changed.
        WM_TIMER | WM_POWERBROADCAST | WM_TIMECHANGE | STATUS_CHANGED | USAGE_CHANGED
        | WM_SETTINGCHANGE => {
            if msg == WM_POWERBROADCAST && matches!(w.0, 7 | 18) {
                app::menu_bar_accessories_reset();
            }
            if msg == WM_POWERBROADCAST && w.0 == PBT_POWERSETTINGCHANGE as usize {
                // SAFETY: Windows owns the setting payload for this message.
                unsafe {
                    muelle_shell::power::power_setting_changed(l);
                }
            }
            if !TICK_PENDING.swap(true, Ordering::Relaxed) {
                // SAFETY: Posting to our own live window.
                unsafe {
                    let _ = PostMessageW(Some(hwnd), TICK, WPARAM(0), LPARAM(0));
                }
            }
        }
        TICK => {
            TICK_PENDING.store(false, Ordering::Relaxed);
            app::menu_bar_tick();
        }
        // SAFETY: Standard forwarding of unhandled messages.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

unsafe extern "system" fn outside_click_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0
        && matches!(
            w.0 as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    {
        // SAFETY: Windows provides an MSLLHOOKSTRUCT for mouse hook actions.
        let point = unsafe { (*(l.0 as *const MSLLHOOKSTRUCT)).pt };
        // The bar whose popup is open, on whichever display.
        let window = ISLAND_HOOK_WINDOW.load(Ordering::Relaxed);
        if window != 0 && !hit_zones(window).keeps(point) {
            {
                // SAFETY: The window remains live until the hook is removed in Drop.
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(window as *mut _)),
                        DISMISS_ISLAND,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }
    // SAFETY: Never consume the click; the target application must receive it.
    unsafe { CallNextHookEx(None, code, w, l) }
}

pub(crate) fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

pub(crate) fn add_visual(
    compositor: &Compositor,
    layers: &VisualCollection,
    brush: &CompositionBrush,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Result<SpriteVisual> {
    let visual = compositor.CreateSpriteVisual()?;
    visual.SetSize(Vector2 {
        X: width,
        Y: height,
    })?;
    visual.SetOffset(Vector3 {
        X: x.round(),
        Y: y.round(),
        Z: 0.0,
    })?;
    visual.SetBrush(brush)?;
    layers.InsertAtTop(&visual)?;
    Ok(visual)
}

#[expect(
    clippy::too_many_arguments,
    reason = "A rounded shape needs its rectangle, radius and two colors"
)]
pub(crate) fn add_rounded_box(
    compositor: &Compositor,
    layers: &VisualCollection,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    fill: Color,
    border: Option<Color>,
) -> Result<()> {
    retained_rounded_box(
        compositor, layers, x, y, width, height, radius, fill, border,
    )
    .map(|_| ())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Same rectangle/color inputs as add_rounded_box; retain geometry for small UI updates"
)]
fn retained_rounded_box(
    compositor: &Compositor,
    layers: &VisualCollection,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    fill: Color,
    border: Option<Color>,
) -> Result<(ShapeVisual, CompositionRoundedRectangleGeometry)> {
    let geometry = compositor.CreateRoundedRectangleGeometry()?;
    let inset = if border.is_some() { 0.5 } else { 0.0 };
    geometry.SetOffset(Vector2 { X: inset, Y: inset })?;
    geometry.SetSize(Vector2 {
        X: (width - inset * 2.0).max(0.0),
        Y: (height - inset * 2.0).max(0.0),
    })?;
    geometry.SetCornerRadius(Vector2 {
        X: radius.min(width / 2.0),
        Y: radius.min(height / 2.0),
    })?;
    let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
    shape.SetFillBrush(&compositor.CreateColorBrushWithColor(fill)?)?;
    if let Some(border) = border {
        shape.SetStrokeBrush(&compositor.CreateColorBrushWithColor(border)?)?;
        shape.SetStrokeThickness(1.0)?;
    }
    let visual = compositor.CreateShapeVisual()?;
    visual.SetSize(Vector2 {
        X: width,
        Y: height,
    })?;
    visual.SetOffset(Vector3 {
        X: x.round(),
        Y: y.round(),
        Z: 0.0,
    })?;
    visual.Shapes()?.Append(&shape)?;
    layers.InsertAtTop(&visual)?;
    Ok((visual, geometry))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Typography and placement are chosen together for panel labels"
)]
fn add_panel_text(
    gfx: &Gfx,
    layers: &VisualCollection,
    value: &str,
    x: f32,
    y: f32,
    scale: f32,
    font_size: f32,
    bold: bool,
    ink: Ink,
    opacity: f32,
) -> Result<LabelBrush> {
    let label = gfx.text_brush_sized(value, scale, font_size, bold, ink)?;
    add_visual(
        &gfx.compositor,
        layers,
        &label.brush.cast()?,
        x,
        y,
        label.width,
        label.height,
    )?
    .SetOpacity(opacity)?;
    Ok(label)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Right-aligned panel labels choose typography and placement together"
)]
fn add_panel_text_right(
    gfx: &Gfx,
    layers: &VisualCollection,
    value: &str,
    right: f32,
    y: f32,
    scale: f32,
    font_size: f32,
    bold: bool,
    ink: Ink,
    opacity: f32,
) -> Result<LabelBrush> {
    let label = gfx.text_brush_sized(value, scale, font_size, bold, ink)?;
    add_visual(
        &gfx.compositor,
        layers,
        &label.brush.cast()?,
        right - label.width,
        y,
        label.width,
        label.height,
    )?
    .SetOpacity(opacity)?;
    Ok(label)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Each provider row draws its own colors, data and measured rectangle"
)]
fn draw_usage_row(
    gfx: &Gfx,
    layers: &VisualCollection,
    provider: Provider,
    usage: &ProviderUsage,
    accent: Color,
    scale: f32,
    light: bool,
    island_width: f32,
    y: f32,
) -> Result<()> {
    let c = &gfx.compositor;
    let px = |logical: f32| (logical * scale).round();
    let ink = if light { Ink::Dark } else { Ink::Light };
    let text = strings::text();
    let left = px(23.0);
    let width = island_width - px(46.0);
    let right = left + width;
    add_rounded_box(
        c,
        layers,
        left + px(12.0),
        y + px(11.0),
        px(32.0),
        px(32.0),
        px(10.0),
        rgba(accent.R, accent.G, accent.B, if light { 31 } else { 41 }),
        None,
    )?;
    if let Some(image) = usage::logo(provider) {
        let icon_size = px(20.0) as u32;
        let image_brush = gfx.icon_brush(image, icon_size)?;
        let brush: CompositionBrush =
            if !matches!(provider, Provider::Claude | Provider::Gemini) && light {
                let tinted = c.CreateMaskBrush()?;
                tinted.SetMask(&image_brush)?;
                tinted.SetSource(&c.CreateColorBrushWithColor(rgba(27, 34, 45, 255))?)?;
                tinted.cast()?
            } else {
                image_brush.cast()?
            };
        add_visual(
            c,
            layers,
            &brush,
            left + px(18.0),
            y + px(17.0),
            icon_size as f32,
            icon_size as f32,
        )?;
    }
    add_panel_text(
        gfx,
        layers,
        provider.name(),
        left + px(53.0),
        y + px(10.0),
        scale,
        14.0,
        true,
        ink,
        1.0,
    )?;
    if let Some(main) = usage.main_window() {
        add_panel_text(
            gfx,
            layers,
            &main.title(),
            left + px(53.0),
            y + px(30.0),
            scale,
            11.5,
            false,
            ink,
            0.72,
        )?;
        add_panel_text_right(
            gfx,
            layers,
            &format!("{}%", main.used_percent),
            right - px(14.0),
            y + px(6.0),
            scale,
            20.0,
            true,
            ink,
            1.0,
        )?;
        add_panel_text_right(
            gfx,
            layers,
            text.usage_used,
            right - px(15.0),
            y + px(31.0),
            scale,
            11.0,
            false,
            ink,
            0.7,
        )?;
        let track_left = left + px(14.0);
        let track_width = width - px(28.0);
        let track_y = y + px(53.0);
        add_rounded_box(
            c,
            layers,
            track_left,
            track_y,
            track_width,
            px(6.0),
            px(3.0),
            if light {
                rgba(54, 73, 95, 43)
            } else {
                rgba(224, 235, 248, 48)
            },
            None,
        )?;
        let fill = track_width * f32::from(main.used_percent) / 100.0;
        if fill > 0.0 {
            add_rounded_box(
                c,
                layers,
                track_left,
                track_y,
                fill,
                px(6.0),
                px(3.0),
                accent,
                None,
            )?;
        }
        if let Some(reset) = main.reset_text() {
            add_panel_text_right(
                gfx,
                layers,
                &format!("{} {reset}", text.usage_resets),
                right - px(14.0),
                y + px(64.0),
                scale,
                11.0,
                false,
                ink,
                0.78,
            )?;
        }
        if usage.state == State::Unavailable
            || usage.age_minutes().is_some_and(|minutes| minutes > 20)
        {
            add_panel_text(
                gfx,
                layers,
                text.usage_stale,
                left + px(14.0),
                y + px(64.0),
                scale,
                11.0,
                false,
                ink,
                0.7,
            )?;
        }
        for (index, secondary) in usage.windows.iter().skip(1).enumerate() {
            add_visual(
                c,
                layers,
                &c.CreateColorBrushWithColor(if light {
                    rgba(50, 68, 88, 24)
                } else {
                    rgba(228, 236, 247, 29)
                })?
                .cast()?,
                left + px(14.0),
                y + px(83.0 + index as f32 * 26.0),
                width - px(28.0),
                px(1.0),
            )?;
            add_panel_text(
                gfx,
                layers,
                &format!("{} · {}%", secondary.title(), secondary.used_percent),
                left + px(14.0),
                y + px(87.0 + index as f32 * 26.0),
                scale,
                11.5,
                true,
                ink,
                0.94,
            )?;
            if let Some(reset) = secondary.reset_text() {
                add_panel_text_right(
                    gfx,
                    layers,
                    &format!("{} {reset}", text.usage_resets),
                    right - px(14.0),
                    y + px(87.0 + index as f32 * 26.0),
                    scale,
                    11.5,
                    false,
                    ink,
                    0.76,
                )?;
            }
        }
    } else {
        let message = match usage.state {
            State::Loading => text.usage_loading,
            State::SignIn if provider == Provider::Claude => text.usage_claude_sign_in,
            State::SignIn if provider == Provider::Gemini => text.usage_gemini_sign_in,
            State::SignIn => text.usage_sign_in,
            State::Ready | State::Unavailable => text.usage_unavailable,
        };
        add_panel_text(
            gfx,
            layers,
            message,
            left + px(53.0),
            y + px(43.0),
            scale,
            12.0,
            false,
            ink,
            0.72,
        )?;
    }
    Ok(())
}

fn usage_row_height(usage: &ProviderUsage) -> f32 {
    ISLAND_ROW_HEIGHT + usage.windows.len().saturating_sub(2) as f32 * 26.0
}

impl MenuBar {
    pub fn create(
        gfx: &Gfx,
        usage_enabled: bool,
        media_enabled: bool,
        auto_hide: bool,
        widgets: MenuBarWidgets,
    ) -> Result<Self> {
        Self::new(gfx, usage_enabled, media_enabled, auto_hide, widgets, None)
    }

    /// A copy of the bar for `display`: its own window and reserved strip,
    /// drawn from the primary bar (see `follow`), with no watchers.
    fn create_mirror(
        gfx: &Gfx,
        display: RECT,
        auto_hide: bool,
        widgets: MenuBarWidgets,
    ) -> Result<Self> {
        let mirror = Mirror {
            display,
            source: None,
        };
        Self::new(gfx, false, false, auto_hide, widgets, Some(mirror))
    }

    fn new(
        gfx: &Gfx,
        usage_enabled: bool,
        media_enabled: bool,
        auto_hide: bool,
        widgets: MenuBarWidgets,
        mirror: Option<Mirror>,
    ) -> Result<Self> {
        let primary = mirror.is_none();
        let (class, procedure) = if primary {
            (
                w!("MuelleMenuBar"),
                bar_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            )
        } else {
            (
                w!("MuelleMenuBarMirror"),
                mirror_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            )
        };
        // SAFETY: Standard class registration and window creation on the UI
        // thread; the window is destroyed in `Drop`.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            // Registering an existing class fails harmlessly.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("Muelle"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            // Without this, the system backdrop brush appears black.
            system::enable_backdrop(hwnd.0 as isize);
            hwnd
        };
        let target = unsafe {
            // SAFETY: `hwnd` is the live window created above.
            gfx.compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, true)?
        };
        // Our compositor owns the transition; do not combine it with DWM's
        // native show/hide effect, which can present a cached opaque frame.
        system::set_window_transitions(hwnd.0 as isize, false);
        let surface = gfx.compositor.CreateContainerVisual()?;
        target.SetRoot(&surface)?;
        let mut bar = Self {
            accessories: None,
            accessories_enabled: false,
            accessory_retry_at: Instant::now() + Duration::from_secs(60),
            monitor: None,
            monitor_reading: muelle_shell::monitor::Reading::default(),
            monitor_widths: (0.0, [0.0; 2]),
            hwnd,
            _target: target,
            surface,
            appbar: AppBar::register(hwnd, APPBAR_CALLBACK),
            app_name: String::new(),
            look: None,
            zones: Vec::new(),
            visible: true,
            auto_hide,
            hide_setting: auto_hide,
            smart: false,
            covered: false,
            revealed: false,
            hide_until: None,
            animation_epoch: 0,
            exit_animation: None,
            panel_pop: false,
            panel_popping: None,
            panel_closing: None,
            leave_grace: false,
            morph: None,
            player_switch_area: None,
            volume_area: None,
            volume_wheel: 0,
            player_motion: PlayerMotion::default(),
            output_menu: None,
            output_menu_opened: None,
            output_hover: None,
            bounds: RECT::default(),
            status: Status {
                bluetooth_on: false,
                network: Network::Offline,
                volume: None,
                buttons: TaskbarButtons::default(),
                privacy: Privacy::default(),
                battery_percentage: false,
            },
            widgets,
            clock_target: None,
            usage: usage_enabled.then(|| UsageMonitor::new(hwnd.0 as isize, USAGE_CHANGED)),
            usage_anchors: Vec::new(),
            cue: None,
            online: None,
            offline_since: None,
            offline_told: false,
            media: media_enabled
                .then(|| media::Watch::start(hwnd, MEDIA_CHANGED))
                .flatten(),
            media_enabled,
            cover: None,
            volume_drag: None,
            seek_gesture: None,
            suppress_seek_release: false,
            pending_volume: None,
            volume_target: None,
            volume_controls: None,
            progress_controls: None,
            progress_timer: false,
            lyrics: (primary && media_enabled && widgets.wants_lyrics())
                .then(|| lyrics::Watch::start(hwnd, MEDIA_CHANGED))
                .flatten(),
            lyrics_view: None,
            lyrics_labels: None,
            lyrics_timer: false,
            live_line: None,
            live_tuck: None,
            live_hover: false,
            tip: None,
            tip_over: false,
            timer_open: false,
            timer: timer::TimerView::default(),
            artist_link: None,
            artist_hover: false,
            live_span: Span::default(),
            usage_scroll: 0.0,
            usage_viewport: None,
            suppress_volume_release: false,
            panel: None,
            visual_height: 0,
            triggers_span: Span::default(),
            panel_span: Span::default(),
            walk_span: Span::default(),
            island_hits: Vec::new(),
            outside_click_hook: None,
            keyboard: None,
            bluetooth: primary
                .then(|| bluetooth::Monitor::new(hwnd.0 as isize, BLUETOOTH_CHANGED).ok())
                .flatten(),
            volume_row_span: Span::default(),
            _network: primary
                .then(|| NetworkWatch::new(hwnd.0 as isize, STATUS_CHANGED))
                .flatten(),
            privacy_watch: primary
                .then(|| status::watch_privacy(hwnd.0 as isize, REGISTRY_CHANGED))
                .flatten(),
            tray: primary
                .then(|| tray::Watch::new(hwnd.0 as isize, TRAY_CHANGED))
                .flatten(),
            tray_registry: primary
                .then(|| {
                    RegistryWatch::new(
                        tray::registry_path(),
                        true,
                        hwnd.0 as isize,
                        TRAY_REGISTRY_CHANGED,
                    )
                })
                .flatten(),
            settings_watch: primary
                .then(|| status::watch_taskbar_settings(hwnd.0 as isize, REGISTRY_CHANGED))
                .flatten(),
            search_watch: primary
                .then(|| status::watch_search_settings(hwnd.0 as isize, REGISTRY_CHANGED))
                .flatten(),
            _saver_watch: primary.then(|| muelle_shell::power::SaverWatch::new(hwnd.0 as isize)),
            audio: primary
                .then(|| AudioWatch::new(hwnd.0 as isize, AUDIO_CHANGED))
                .flatten(),
            mirror,
            mirrors: Vec::new(),
            active_display: None,
        };
        // A copy draws once the primary bar gives it something to draw.
        if primary {
            AUDIO_TICK_PENDING.store(false, Ordering::Relaxed);
            bar.update_status();
            bar.refresh(gfx)?;
            bar.schedule_next_minute();
        }
        Ok(bar)
    }

    pub fn set_app_name(&mut self, gfx: &Gfx, name: &str) -> Result<()> {
        // The transient music popup is keyboard-active, not a new document
        // app. Keep the app name that was shown when the user opened it.
        if self
            .keyboard
            .as_ref()
            .is_some_and(keyboard::MusicKeyboard::owns_focus)
        {
            return Ok(());
        }
        if self.app_name == name {
            return Ok(());
        }
        name.clone_into(&mut self.app_name);
        self.refresh(gfx)
    }

    /// Hidden while an app is full screen.
    /// How tall the bar is at `scale`: the strip it keeps at the top of the
    /// primary display unless it hides itself. A side dock starts below it.
    pub fn strip_height(scale: f32) -> i32 {
        (HEIGHT * scale).round() as i32
    }

    pub fn set_visible(&mut self, visible: bool) -> Result<()> {
        if !visible {
            self.keyboard = None;
            self.cancel_progress();
            self.release_volume(None)?;
        }
        if self.visible == visible {
            return Ok(());
        }
        self.visible = visible;
        if !visible && self.auto_hide {
            self.revealed = false;
        }
        self.place()
    }

    pub fn set_auto_hide(&mut self, auto_hide: bool) -> Result<()> {
        for mirror in &mut self.mirrors {
            mirror.set_auto_hide(auto_hide)?;
        }
        if self.hide_setting == auto_hide {
            return Ok(());
        }
        self.hide_setting = auto_hide;
        self.apply_hiding()
    }

    /// Intelligent hiding on or off (see `smart`).
    pub fn set_smart_hide(&mut self, smart: bool) -> Result<()> {
        for mirror in &mut self.mirrors {
            mirror.set_smart_hide(smart)?;
        }
        if self.smart == smart {
            return Ok(());
        }
        self.smart = smart;
        self.apply_hiding()
    }

    /// A change of setting applies at once, without animation.
    fn apply_hiding(&mut self) -> Result<()> {
        self.auto_hide = self.hide_setting || (self.smart && self.covered);
        self.revealed = false;
        self.hide_until = None;
        // The reserved strip may change even when hiding does not.
        self.place()
    }

    /// Whether the bar keeps a strip of the screen for itself, so windows
    /// are maximized below it: only while it neither auto-hides nor hides
    /// intelligently.
    fn reserves(&self) -> bool {
        !self.hide_setting && !self.smart
    }

    /// Where the bar is on screen, shown or not.
    pub fn bounds(&self) -> RECT {
        self.bounds
    }

    /// The other displays that show a copy of the bar: copies for displays
    /// no longer listed go, new ones are made and drawn at once.
    pub fn set_displays(&mut self, gfx: &Gfx, displays: &[RECT]) -> Result<()> {
        self.mirrors.retain(|bar| {
            bar.mirror
                .as_ref()
                .is_some_and(|mirror| displays.contains(&mirror.display))
        });
        for &display in displays {
            if self.mirrors.iter().any(|bar| {
                bar.mirror
                    .as_ref()
                    .is_some_and(|mirror| mirror.display == display)
            }) {
                continue;
            }
            let mut bar = Self::create_mirror(gfx, display, self.hide_setting, self.widgets)?;
            bar.set_smart_hide(self.smart)?;
            bar.set_clock_target(self.clock_target.as_deref());
            bar.visible = self.visible;
            self.mirrors.push(bar);
        }
        // The name dims on the other displays only while there are some.
        self.refresh(gfx)
    }

    /// The display of the window in front changed: the app name dims on
    /// the bars of the others.
    pub fn set_active_display(&mut self, gfx: &Gfx, display: Option<RECT>) -> Result<()> {
        if self.active_display == display {
            return Ok(());
        }
        self.active_display = display;
        self.refresh(gfx)
    }

    /// The copies, with the display each is on.
    pub fn mirrors_mut(&mut self) -> impl Iterator<Item = (RECT, &mut MenuBar)> {
        self.mirrors.iter_mut().filter_map(|bar| {
            let display = bar.mirror.as_ref()?.display;
            Some((display, bar))
        })
    }

    /// This bar or its copy whose window is `hwnd`.
    pub fn bar_mut(&mut self, hwnd: isize) -> Option<&mut MenuBar> {
        if self.hwnd.0 as isize == hwnd {
            return Some(self);
        }
        self.mirrors
            .iter_mut()
            .find(|bar| bar.hwnd.0 as isize == hwnd)
    }

    /// The strips the bar and its copies keep for themselves.
    pub fn reserved_strips(&self) -> Vec<RECT> {
        std::iter::once(self)
            .chain(&self.mirrors)
            .filter_map(MenuBar::reserved_strip)
            .collect()
    }

    /// Draws the primary bar's `look` on this copy's display.
    fn follow(&mut self, gfx: &Gfx, primary: &Look, active: Option<RECT>) -> Result<()> {
        let Some(mirror) = &mut self.mirror else {
            return Ok(());
        };
        let display = mirror.display;
        let Some(monitor) = system::monitor_at(POINT {
            x: display.left + (display.right - display.left) / 2,
            y: display.top + (display.bottom - display.top) / 2,
        }) else {
            return Ok(());
        };
        let mut look = primary.clone();
        look.screen = monitor.screen;
        look.scale = monitor.scale;
        // Its own popup, if open there.
        look.panel = self.panel;
        look.dim_app = active.is_some_and(|active| active != display);
        mirror.source = Some(look.clone());
        // Whether there is a volume to slide, as on the primary bar.
        self.status = look.status;
        self.apply_look(gfx, look)
    }

    fn sync_mirrors(&mut self, gfx: &Gfx) {
        if self.mirrors.is_empty() {
            return;
        }
        let Some(look) = self.look.take() else {
            return;
        };
        let active = self.active_display;
        // One popup at a time: the primary bar's closes the copies'.
        let open_here = self.has_open();
        for index in 0..self.mirrors.len() {
            let result = self.lend(index, |bar| {
                if open_here && bar.has_open() {
                    bar.dismiss_island(gfx)?;
                }
                bar.follow(gfx, &look, active)
            });
            if let Err(error) = result {
                muelle_shell::log::line(&format!("barra superior en otra pantalla: {error:#}"));
            }
        }
        self.look = Some(look);
        self.sync_progress_watch();
    }

    /// Runs `action` on the copy at `index` with the primary bar's player,
    /// volume and usage readers: its popups show and control the same ones,
    /// and nothing is read twice. They come back afterwards.
    fn lend<R>(&mut self, index: usize, action: impl FnOnce(&mut MenuBar) -> R) -> R {
        let bar = &mut self.mirrors[index];
        bar.media = self.media.take();
        bar.audio = self.audio.take();
        bar.usage = self.usage.take();
        bar.tray = self.tray.take();
        let result = action(bar);
        self.media = bar.media.take();
        self.audio = bar.audio.take();
        self.usage = bar.usage.take();
        self.tray = bar.tray.take();
        result
    }

    /// Runs `action` on this bar or its copy whose window is `hwnd`. One
    /// popup at a time: opening one closes any other bar's.
    pub fn with_bar<R>(
        &mut self,
        gfx: &Gfx,
        hwnd: isize,
        action: impl FnOnce(&mut MenuBar) -> Result<R>,
    ) -> Result<Option<R>> {
        let result = if self.hwnd.0 as isize == hwnd {
            action(self)?
        } else {
            let Some(index) = self
                .mirrors
                .iter()
                .position(|bar| bar.hwnd.0 as isize == hwnd)
            else {
                return Ok(None);
            };
            let result = self.lend(index, action)?;
            self.sync_progress_watch();
            // Put away there, or Caffeine turned on or off, or the timer
            // started or stopped: here too.
            if self.look.as_ref().is_some_and(|look| {
                look.lyrics_tucked != lyrics::tucked()
                    || look.awake != caffeine::is_on()
                    || look.timer != self.timer_face()
            }) {
                self.refresh(gfx)?;
            }
            result
        };
        self.close_other_panels(gfx, hwnd)?;
        Ok(Some(result))
    }

    /// Whether a popup or the work timer is open on this bar.
    fn has_open(&self) -> bool {
        self.panel.is_some() || self.timer_open
    }

    /// Closes the popups of the bars other than `hwnd` once it has one open.
    fn close_other_panels(&mut self, gfx: &Gfx, hwnd: isize) -> Result<()> {
        let opened = std::iter::once(&*self)
            .chain(&self.mirrors)
            .any(|bar| bar.hwnd.0 as isize == hwnd && bar.has_open());
        if !opened {
            return Ok(());
        }
        if self.hwnd.0 as isize != hwnd && self.has_open() {
            self.dismiss_island(gfx)?;
        }
        for index in 0..self.mirrors.len() {
            if self.mirrors[index].hwnd.0 as isize != hwnd && self.mirrors[index].has_open() {
                self.lend(index, |bar| bar.dismiss_island(gfx))?;
            }
        }
        Ok(())
    }

    /// Intelligent hiding: whether the window in front reaches under the
    /// bar. It slides away as when the pointer leaves an auto-hiding bar,
    /// unless the pointer is on it, and slides back once nothing covers it;
    /// meanwhile the top edge reveals it as usual.
    pub fn set_covered(&mut self, gfx: &Gfx, covered: bool) -> Result<()> {
        if self.covered == covered {
            return Ok(());
        }
        self.covered = covered;
        if !self.smart || self.hide_setting {
            return Ok(());
        }
        if covered {
            // It is on screen now: hide it the way a leaving pointer does.
            self.auto_hide = true;
            self.revealed = true;
            let mut point = POINT::default();
            // SAFETY: Read-only cursor query.
            let on_bar = unsafe { GetCursorPos(&mut point) }.is_ok()
                && point.x >= self.bounds.left
                && point.x < self.bounds.right
                && point.y >= self.bounds.top
                && point.y < self.bounds.bottom;
            if on_bar || self.panel.is_some() || self.volume_drag.is_some() {
                // In use: it goes once the pointer leaves, as usual.
                return self.place();
            }
            return self.hover(gfx, false);
        }
        let was_hidden = self.auto_hide && !self.revealed;
        self.auto_hide = false;
        self.revealed = false;
        self.hide_until = None;
        self.animation_epoch = self.animation_epoch.wrapping_add(1);
        self.exit_animation = None;
        self.place()?;
        if was_hidden && self.visible && system::animations_enabled() {
            // `place` showed it in its final state; slide it in from there.
            self.surface
                .SetOffset(Vector3::new(0.0, -self.reveal_lift(), 0.0))?;
            self.surface.SetOpacity(0.0)?;
            if let Err(error) = self.animate_visibility(gfx, true) {
                muelle_shell::log::line(&format!("animación de barra superior: {error:#}"));
                self.reset_surface()?;
            }
        }
        // Content is not refreshed while hidden.
        self.refresh(gfx)
    }

    pub fn set_usage_enabled(&mut self, gfx: &Gfx, enabled: bool) -> Result<()> {
        if self.usage.is_some() == enabled {
            return Ok(());
        }
        self.usage = enabled.then(|| UsageMonitor::new(self.hwnd.0 as isize, USAGE_CHANGED));
        self.refresh(gfx)
    }

    /// Shows or hides what is playing. Off, the media watch stops too, so
    /// nothing follows playback changes.
    pub fn set_media_enabled(&mut self, gfx: &Gfx, enabled: bool) -> Result<()> {
        if self.media_enabled == enabled {
            return Ok(());
        }
        self.media_enabled = enabled;
        self.media = enabled
            .then(|| media::Watch::start(self.hwnd, MEDIA_CHANGED))
            .flatten();
        self.sync_lyrics_watch();
        self.refresh(gfx)
    }

    pub fn set_accessories_enabled(&mut self, gfx: &Gfx, enabled: bool) -> Result<()> {
        if self.accessories_enabled == enabled {
            return Ok(());
        }
        self.accessories_enabled = enabled;
        if enabled {
            self.restart_accessories(gfx)
        } else {
            self.accessories = None;
            self.refresh(gfx)
        }
    }

    pub fn accessories_changed(&mut self, gfx: &Gfx) -> Result<()> {
        if self.accessories_enabled && self.visible && (!self.auto_hide || self.revealed) {
            self.refresh(gfx)?;
        }
        Ok(())
    }

    pub fn restart_accessories(&mut self, gfx: &Gfx) -> Result<()> {
        // Resume/audio notifications and the minute tick must never start a
        // disabled reader, including after a previously enabled one failed.
        if !self.accessories_enabled {
            return Ok(());
        }
        self.accessory_retry_at = Instant::now() + Duration::from_secs(60);
        self.accessories = None;
        self.accessories = accessories::Monitor::new(
            self.hwnd.0 as isize,
            ACCESSORIES_CHANGED,
            self.visible && (!self.auto_hide || self.revealed),
        )
        .inspect_err(|error| eprintln!("muelle: accesorios: {error:#}"))
        .ok();
        self.refresh(gfx)
    }

    pub fn set_widgets(&mut self, gfx: &Gfx, widgets: MenuBarWidgets) -> Result<()> {
        if self.widgets == widgets {
            return Ok(());
        }
        self.widgets = widgets;
        self.sync_lyrics_watch();
        self.refresh(gfx)
    }

    /// Off, the watch stops too: nothing is looked up.
    fn sync_lyrics_watch(&mut self) {
        let wanted = self.widgets.wants_lyrics() && self.media_enabled && self.mirror.is_none();
        if wanted != self.lyrics.is_some() {
            self.lyrics = wanted
                .then(|| lyrics::Watch::start(self.hwnd, MEDIA_CHANGED))
                .flatten();
        }
    }

    fn lyrics_of(&self, track: Option<&Track>) -> lyrics::State {
        self.lyrics
            .as_ref()
            .map_or(lyrics::State::Off, |watch| watch.follow(track))
    }

    /// The volume slider under the speaker icon (issue #55).
    fn open_volume_panel(&mut self, gfx: &Gfx) -> Result<()> {
        self.panel = Some(Island::Volume);
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: `track` describes our live window.
        unsafe { TrackMouseEvent(&mut track)? };
        self.refresh(gfx)
    }

    /// What clicking the clock opens; `None` for the notification center.
    pub fn set_clock_target(&mut self, target: Option<&str>) {
        for mirror in &mut self.mirrors {
            mirror.set_clock_target(target);
        }
        if self.clock_target.as_deref() != target {
            self.clock_target = target.map(str::to_owned);
        }
    }

    /// The pointer reached the top edge or left the bar.
    pub fn hover(&mut self, gfx: &Gfx, inside: bool) -> Result<()> {
        if (self.volume_drag.is_some() || self.seeking()) && !inside {
            return Ok(());
        }
        if !inside && self.has_open() {
            self.panel = None;
            self.timer_open = false;
            self.refresh(gfx)?;
        }
        if !self.auto_hide || self.revealed == inside {
            return Ok(());
        }
        let was_hiding = self.hide_until.is_some();
        let animated = self.visible && system::animations_enabled();
        self.animation_epoch = self.animation_epoch.wrapping_add(1);
        self.exit_animation = None;
        self.revealed = inside;
        self.hide_until = (!inside && animated)
            .then(|| Instant::now() + Duration::from_millis(u64::from(HIDE_FALLBACK_MS)));
        if !animated {
            self.reset_surface()?;
        } else if inside && !was_hiding {
            self.surface
                .SetOffset(Vector3::new(0.0, -self.reveal_lift(), 0.0))?;
            self.surface.SetOpacity(0.0)?;
        }
        self.place()?;
        if animated && let Err(error) = self.animate_visibility(gfx, inside) {
            muelle_shell::log::line(&format!("animación de barra superior: {error:#}"));
            self.hide_until = None;
            self.reset_surface()?;
            self.place()?;
        }
        if inside {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is a valid structure with its size initialized.
            unsafe { TrackMouseEvent(&mut track)? };
        }
        self.refresh(gfx)
    }

    fn reveal_lift(&self) -> f32 {
        (self.bounds.bottom - self.bounds.top) as f32 * 0.3
    }

    fn animate_visibility(&mut self, gfx: &Gfx, shown: bool) -> Result<()> {
        let c = &gfx.compositor;
        let ease = if shown {
            c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?
        } else {
            c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(1.0, 1.0))?
        };
        let duration = TimeSpan {
            Duration: i64::from(if shown { REVEAL_MS } else { HIDE_MS }) * 10_000,
        };
        let slide = c.CreateScalarKeyFrameAnimation()?;
        slide.SetDuration(duration)?;
        slide.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        slide.InsertKeyFrameWithEasingFunction(
            1.0,
            if shown { 0.0 } else { -self.reveal_lift() },
            &ease,
        )?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration)?;
        fade.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        fade.InsertKeyFrameWithEasingFunction(1.0, if shown { 1.0 } else { 0.0 }, &ease)?;
        let batch = (!shown)
            .then(|| c.CreateScopedBatch(CompositionBatchTypes::Animation))
            .transpose()?;
        let started = (|| -> Result<()> {
            self.surface.StartAnimation(h!("Offset.Y"), &slide)?;
            self.surface.StartAnimation(h!("Opacity"), &fade)?;
            Ok(())
        })();
        if let Some(batch) = batch {
            let window = self.hwnd.0 as isize;
            let epoch = self.animation_epoch;
            let completed = batch.Completed(&TypedEventHandler::new(move |_, _| {
                // SAFETY: Only scalar state is posted back to the UI thread.
                // A cancelled transition's already queued reply is ignored.
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(window as *mut _)),
                        HIDE_ANIMATION_DONE,
                        WPARAM(epoch),
                        LPARAM(0),
                    );
                }
                Ok(())
            }));
            // Register before ending the scope. End it even on failure so
            // unrelated later animations cannot become part of this exit.
            let ended = batch.End();
            started?;
            ended?;
            let completed = completed?;
            self.exit_animation = Some(ExitAnimation { batch, completed });
        } else {
            started?;
        }
        Ok(())
    }

    fn park_surface(&self) -> Result<()> {
        self.surface.StopAnimation(h!("Offset.Y"))?;
        self.surface.StopAnimation(h!("Opacity"))?;
        self.surface
            .SetOffset(Vector3::new(0.0, -self.reveal_lift(), 0.0))?;
        self.surface.SetOpacity(0.0)?;
        Ok(())
    }

    fn reset_surface(&self) -> Result<()> {
        self.surface.StopAnimation(h!("Offset.Y"))?;
        self.surface.StopAnimation(h!("Opacity"))?;
        self.surface.SetOffset(Vector3::new(0.0, 0.0, 0.0))?;
        self.surface.SetOpacity(1.0)?;
        Ok(())
    }

    pub fn finish_hide(&mut self, gfx: &Gfx, completed_epoch: Option<usize>) -> Result<()> {
        let mut point = POINT::default();
        // SAFETY: Read-only cursor query before completing an exit transition.
        unsafe { GetCursorPos(&mut point)? };
        self.finish_hide_at(gfx, Instant::now(), point, completed_epoch)
    }

    fn finish_hide_at(
        &mut self,
        gfx: &Gfx,
        now: Instant,
        point: POINT,
        completed_epoch: Option<usize>,
    ) -> Result<()> {
        // A queued timer from a cancelled transition cannot hide a reopened bar.
        if completed_epoch.is_some_and(|epoch| epoch != self.animation_epoch) {
            return Ok(());
        }
        let Some(deadline) = self.hide_until else {
            return Ok(());
        };
        self.pointer_left_at(gfx, point)?;
        if self.hide_until.is_none() {
            return Ok(());
        }
        if completed_epoch.is_some() || now >= deadline {
            self.hide_until = None;
            self.exit_animation = None;
        }
        self.place()
    }

    /// A leave notification can already be queued when the hidden window is
    /// shown. Check the pointer rather than hiding a newly revealed bar on it.
    pub fn check_pointer(&mut self, gfx: &Gfx) -> Result<()> {
        if self.has_open() {
            // SAFETY: Read-only Escape state; checked only while a popup is open.
            if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1B) } < 0 {
                return self.dismiss_island(gfx);
            }
        }
        let mut point = POINT::default();
        // SAFETY: Read-only cursor query in the same DPI context as `bounds`.
        unsafe { GetCursorPos(&mut point)? };
        // Off the output menu's rows now, the highlight goes.
        let (x, y) = (
            (point.x - self.bounds.left) as f32,
            (point.y - self.bounds.top) as f32,
        );
        self.hover_output(x, y)?;
        self.hover_live_line(x, y)?;
        self.hover_artist(x, y)?;
        self.hover_tip(gfx, x, y)?;
        self.pointer_left_at(gfx, point)
    }

    /// The live line's button fades in under the pointer, and out again.
    fn hover_live_line(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(live) = &self.live_line else {
            return Ok(());
        };
        // Put away, the island itself brings out the microphone.
        let tucked = lyrics::tucked();
        let (left, right) = if tucked {
            let (mic_left, ..) = live.mic_hit.bounds;
            (
                if self.live_hover {
                    mic_left
                } else {
                    self.triggers_span.left
                },
                self.triggers_span.right,
            )
        } else {
            (self.live_span.left, self.live_span.right)
        };
        let over = !(tucked && self.panel.is_some())
            && x >= left
            && x < right
            && y >= 0.0
            && y < (self.bounds.bottom - self.bounds.top) as f32;
        if over == self.live_hover {
            return Ok(());
        }
        self.live_hover = over;
        let c = live.button.Compositor()?;
        let fade = |to: f32| -> Result<ScalarKeyFrameAnimation> {
            let fade = c.CreateScalarKeyFrameAnimation()?;
            fade.SetDuration(duration_ms(LIVE_HOVER_MS))?;
            fade.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
            fade.InsertKeyFrame(1.0, to)?;
            Ok(fade)
        };
        if tucked {
            let to = if over { live.mic_home } else { live.mic_hidden };
            if system::animations_enabled() {
                slide_mic(&c, &live.mic, None, to, over)?;
            } else {
                live.mic.SetOffset(Vector3::new(to, 0.0, 0.0))?;
                live.mic.SetOpacity(if over { 1.0 } else { 0.0 })?;
            }
            self.island_hits
                .retain(|hit| !matches!(hit.action, IslandAction::TuckLyrics(false)));
            if over {
                // Before the island's own, which it overlaps a little.
                self.island_hits.insert(0, live.mic_hit);
            }
        } else {
            let (opacity, inset) = if over {
                (1.0, live.covered)
            } else {
                (0.0, 0.0)
            };
            live.button.StartAnimation(h!("Opacity"), &fade(opacity)?)?;
            live.clip.StartAnimation(h!("RightInset"), &fade(inset)?)?;
        }
        if over {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `track` describes our live window.
            unsafe { TrackMouseEvent(&mut track)? };
        }
        Ok(())
    }

    /// Underlines the artist under the pointer, as a link, and lets it go.
    fn hover_artist(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(link) = &self.artist_link else {
            self.artist_hover = false;
            return Ok(());
        };
        let over = self.output_menu.is_none() && self.panel_closing.is_none() && link.hit.at(x, y);
        if over == self.artist_hover {
            return Ok(());
        }
        self.artist_hover = over;
        let to = if over { ARTIST_OPACITY } else { 0.0 };
        if !system::animations_enabled() {
            link.underline.SetOpacity(to)?;
            return Ok(());
        }
        let c = link.underline.Compositor()?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration_ms(ARTIST_HOVER_MS))?;
        fade.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        fade.InsertKeyFrame(1.0, to)?;
        link.underline.StartAnimation(h!("Opacity"), &fade)?;
        Ok(())
    }

    /// Lights the output menu's row under the pointer, as macOS menus do:
    /// the soft wash jumps from row to row and fades away off the rows.
    fn hover_output(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(hover) = &mut self.output_hover else {
            return Ok(());
        };
        let row = hover.rows.iter().position(|(left, top, right, bottom, _)| {
            x >= *left && x < *right && y >= *top && y < *bottom
        });
        if row == hover.current {
            return Ok(());
        }
        let was_lit = hover.current.is_some();
        hover.current = row;
        let c = hover.highlight.Compositor()?;
        let fade = |to: f32| -> Result<()> {
            let fade = c.CreateScalarKeyFrameAnimation()?;
            fade.SetDuration(duration_ms(OUTPUT_HOVER_FADE_MS))?;
            fade.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
            fade.InsertKeyFrame(1.0, to)?;
            hover.highlight.StartAnimation(h!("Opacity"), &fade)?;
            Ok(())
        };
        match row {
            Some(index) => {
                let offset = hover.highlight.Offset()?;
                hover
                    .highlight
                    .SetOffset(Vector3::new(offset.X, hover.rows[index].4, 0.0))?;
                if !was_lit {
                    fade(1.0)?;
                }
            }
            None => fade(0.0)?,
        }
        Ok(())
    }

    fn pointer_left_at(&mut self, gfx: &Gfx, point: POINT) -> Result<()> {
        let x = (point.x - self.bounds.left) as f32;
        if self.seeking() {
            self.move_progress(x);
            if !primary_button_pressed() {
                self.release_progress(Some(x));
            }
            return self.progress_tick(gfx);
        }
        if let Some(span) = self.volume_drag {
            let y = (point.y - self.bounds.top) as f32;
            self.queue_volume(span, y);
            // A nonactivating background window may not receive mouse-up
            // outside its visible bounds. Reuse the existing popup pointer
            // check to finish the gesture without ever stealing app focus.
            let pressed = primary_button_pressed();
            if pressed {
                return self.paint_volume_preview(gfx);
            }
            self.release_volume(Some(y))?;
        }
        let within_bar = point.x >= self.bounds.left
            && point.x < self.bounds.right
            && point.y >= self.bounds.top
            && point.y < self.bounds.bottom;
        // Include the gap between the island and its popup so crossing it
        // does not close the popup before the pointer reaches its controls.
        let within_panel = self.panel.is_some()
            && x >= self.panel_span.left
            && x < self.panel_span.right
            && point.y >= self.bounds.bottom
            && point.y < hit_zones(self.hwnd.0 as isize).panel_bottom;
        if within_panel {
            self.return_to_island();
        }
        if (within_bar || within_panel) && self.hide_until.is_some() {
            self.hover(gfx, true)?;
        } else if !within_bar && !within_panel {
            if self.panel_closing.is_some() {
                return Ok(()); // The bar can go once the notch has closed.
            }
            if self.panel.is_some_and(|panel| panel != Island::Volume) || self.timer_open {
                // A moment to come back before the panel drifts shut.
                self.leave_island();
                return Ok(());
            }
            self.hover(gfx, false)?;
        }
        Ok(())
    }

    /// Leaving the island sideways still stays inside the full-width bar window.
    pub fn pointer_moved(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        if self.seeking() {
            self.move_progress(x);
            return self.progress_tick(gfx);
        }
        if let Some(span) = self.volume_drag {
            self.queue_volume(span, y);
            return self.paint_volume_preview(gfx);
        }
        self.hover_output(x, y)?;
        self.hover_live_line(x, y)?;
        self.hover_artist(x, y)?;
        self.hover_tip(gfx, x, y)?;
        let span = if y >= (self.bounds.bottom - self.bounds.top) as f32 {
            self.panel_span
        } else if self.panel == Some(Island::Volume) {
            // Opened from the speaker, not the island: resting on it, or above
            // the slider, keeps it open; moving along the bar closes it.
            self.volume_row_span
        } else {
            self.island_row_span()
        };
        let left = if self.timer_open {
            !self.on_timer(x, y)
        } else {
            self.panel.is_some() && (x < span.left || x >= span.right)
        };
        if left {
            if self.panel == Some(Island::Volume) {
                self.dismiss_island(gfx)?;
            } else {
                self.leave_island();
            }
        } else {
            self.return_to_island();
        }
        self.hover(gfx, true)
    }

    /// Closes whatever is open: the island's panel, or the work timer.
    pub fn dismiss_island(&mut self, gfx: &Gfx) -> Result<()> {
        self.close_island(gfx, NotchMotion::Close)?;
        self.close_timer(gfx)
    }

    /// The pointer has wandered off the open panel, or timer: rather than
    /// closing at once, it gives the pointer `LEAVE_GRACE_MS` to come back.
    fn leave_island(&mut self) {
        if self.leave_grace || self.panel_closing.is_some() || !self.has_open() {
            return;
        }
        self.leave_grace = true;
        // SAFETY: A timer on our own live window.
        unsafe { SetTimer(Some(self.hwnd), LEAVE_GRACE_TIMER, LEAVE_GRACE_MS, None) };
    }

    /// The pointer is back on the panel in time: it stays open.
    fn return_to_island(&mut self) {
        if std::mem::take(&mut self.leave_grace) {
            // SAFETY: Our own window's timer; harmless if it is not set.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), LEAVE_GRACE_TIMER);
            }
        }
    }

    /// The pointer stayed away: the panel drifts shut.
    pub fn leave_grace_over(&mut self, gfx: &Gfx) -> Result<()> {
        if !self.leave_grace {
            return Ok(()); // A late timer after the pointer came back.
        }
        self.return_to_island();
        // A drag or seek still running keeps it open; the next leave retries.
        if self.volume_drag.is_some() || self.seeking() {
            return Ok(());
        }
        if self.timer_open {
            self.close_timer(gfx)?;
            // The pointer is away: an auto-hiding bar can go now too.
            return self.check_pointer(gfx);
        }
        self.close_island(gfx, NotchMotion::Drift)
    }

    fn close_island(&mut self, gfx: &Gfx, motion: NotchMotion) -> Result<()> {
        self.return_to_island();
        if self.panel_closing.is_some() {
            return Ok(()); // Already shrinking back into the notch.
        }
        self.cancel_progress();
        self.release_volume(None)?;
        if self.panel.is_none() {
            return Ok(());
        }
        if self.output_menu.take().is_some() {
            // Its menu goes first, so the notch closes on its own.
            self.refresh(gfx)?;
        }
        if self.visible
            && system::animations_enabled()
            && let Some(morph) = &self.morph
        {
            // The notch shrinks back first; the timer then closes the panel.
            self.panel_popping = None;
            self.panel_closing = Some((Instant::now(), motion));
            let started = (|| -> Result<()> {
                morph
                    .shape
                    .animate(&gfx.compositor, morph.notch, motion, 0.0)?;
                if let Some(capsule) = &morph.capsule {
                    fade_out(&gfx.compositor, capsule, motion.ms(), 0.0)?;
                }
                Ok(())
            })();
            // SAFETY: A timer on our own live window.
            unsafe { SetTimer(Some(self.hwnd), PANEL_CLOSE_TIMER, motion.ms(), None) };
            if started.is_ok() {
                return Ok(());
            }
            self.cancel_panel_close();
        }
        self.panel = None;
        self.refresh(gfx)?;
        if motion == NotchMotion::Drift {
            // The pointer is away: an auto-hiding bar can go now too.
            self.check_pointer(gfx)?;
        }
        Ok(())
    }

    /// Where the island takes the pointer in the bar's row: the notch, and
    /// the top of a panel the notch has grown into, which covers the bar.
    fn island_row_span(&self) -> Span {
        let mut row = self.triggers_span;
        if self.morph.is_some() {
            row.left = row.left.min(self.panel_span.left);
            row.right = row.right.max(self.panel_span.right);
        }
        // The live line opens and closes the player too.
        if self.live_span.width() > 0.0 {
            row.left = row.left.min(self.live_span.left);
        }
        row
    }

    /// The notch has shrunk back: the panel closes for real.
    pub fn finish_panel_close(&mut self, gfx: &Gfx) -> Result<()> {
        if self.cancel_panel_close() {
            self.panel = None;
            self.refresh(gfx)?;
            // Closed while the pointer is away: an auto-hiding bar goes now.
            self.check_pointer(gfx)?;
        }
        Ok(())
    }

    /// Stops a running notch closing, saying whether there was one.
    fn cancel_panel_close(&mut self) -> bool {
        // SAFETY: Our own window's timer; harmless if it is not set.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), PANEL_CLOSE_TIMER);
        }
        self.panel_closing.take().is_some()
    }

    /// The strip of the screen the bar covers for good, if any: none while it
    /// auto-hides or is hidden for a full-screen app.
    pub fn reserved_strip(&self) -> Option<RECT> {
        (self.visible && self.reserves()).then_some(self.bounds)
    }

    /// Positions the window and reserves (or frees) its strip of the screen.
    fn place(&mut self) -> Result<()> {
        self.sync_progress_watch();
        let bounds = self.bounds;
        let bar_height = bounds.bottom - bounds.top;
        if bar_height <= 0 {
            return Ok(());
        }
        let hidden = self.auto_hide && !self.revealed;
        if !self.visible || !self.auto_hide {
            self.hide_until = None;
            self.exit_animation = None;
        }
        let on_screen = self.visible && (!hidden || self.hide_until.is_some());
        if let Some(monitor) = &self.accessories {
            monitor.set_visible(on_screen && !hidden);
        }
        self.sync_monitor(self.visible && !hidden);
        if !on_screen {
            // Keep the hidden tree transparent. Restoring opacity here races
            // HWND hiding and flashes its last opaque frame on the next show.
            self.park_surface()?;
        } else if !self.auto_hide {
            self.reset_surface()?;
        }
        // An auto-hiding or intelligent bar leaves the whole screen to the
        // windows.
        let strip = if self.reserves() { bar_height } else { 0 };
        if let Some(appbar) = &mut self.appbar {
            appbar.reserve(Edge::Top, bounds, strip);
        }
        // Hidden, the bar keeps no window on screen, not even a thin strip:
        // a strip along the top edge took the clicks meant for the close
        // button of maximized windows and for browser tabs. The edge watcher
        // watches the pointer instead.
        let show = if on_screen {
            SWP_SHOWWINDOW
        } else {
            SWP_HIDEWINDOW
        };
        // SAFETY: Our own live window.
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                self.visual_height,
                SWP_NOACTIVATE | show,
            )?;
            if on_screen && (self.auto_hide || self.has_open() || self.tip_over) {
                // TrackMouseEvent may report a leave immediately after showing
                // a window. Check real geometry while revealed, including if
                // no further WM_MOUSEMOVE reaches this window.
                SetTimer(Some(self.hwnd), POINTER_TIMER, POINTER_CHECK_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), POINTER_TIMER);
            }
            let _ = KillTimer(Some(self.hwnd), HIDE_ANIMATION_TIMER);
            if let Some(deadline) = self.hide_until {
                let wait = deadline.saturating_duration_since(Instant::now());
                SetTimer(
                    Some(self.hwnd),
                    HIDE_ANIMATION_TIMER,
                    (wait.as_millis() as u32).max(1),
                    None,
                );
            }
        }
        edge_watch::set_menu_bar(self.hwnd, (self.visible && hidden).then_some(bounds));
        self.release_music_if_hidden();
        self.sync_outside_click_hook()
    }

    /// The edge watcher has verified the pointer's dwell on this bar.
    pub fn edge_rested(&mut self, gfx: &Gfx, point: POINT) -> Result<()> {
        if self.visible && self.auto_hide && !self.revealed {
            if muelle_shell::tracker::caption_button_at(point, self.bounds) {
                edge_watch::retry_on_move(edge_watch::Target::MenuBar(self.hwnd.0 as isize));
            } else {
                self.hover(gfx, true)?;
            }
        }
        Ok(())
    }

    fn sync_outside_click_hook(&mut self) -> Result<()> {
        let needed = (self.panel_span.width() > 0.0 || self.timer_open)
            && self.visible
            && (!self.auto_hide || self.revealed);
        if needed && self.outside_click_hook.is_none() {
            // SAFETY: This process owns the hook procedure and installs the hook
            // only while the panel is visible.
            let module = unsafe { GetModuleHandleW(None)? };
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(outside_click_proc),
                    Some(module.into()),
                    0,
                )?
            };
            ISLAND_HOOK_WINDOW.store(self.hwnd.0 as isize, Ordering::Relaxed);
            self.outside_click_hook = Some(hook);
        } else if !needed && let Some(hook) = self.outside_click_hook {
            // SAFETY: This hook was installed by this MenuBar.
            unsafe { UnhookWindowsHookEx(hook)? };
            self.outside_click_hook = None;
            let _ = ISLAND_HOOK_WINDOW.compare_exchange(
                self.hwnd.0 as isize,
                0,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
        Ok(())
    }

    /// Privacy activity or the user's taskbar preferences changed.
    pub fn registry_changed(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(watch) = &mut self.privacy_watch {
            watch.arm();
        }
        if let Some(watch) = &mut self.settings_watch {
            watch.arm();
        }
        if let Some(watch) = &mut self.search_watch {
            watch.arm();
        }
        // Only reread registry-backed indicators. This event must not trigger
        // network/audio queries, provider scans or accessory discovery.
        self.status.buttons = status::taskbar_buttons();
        self.status.battery_percentage = status::battery_percentage_enabled();
        self.status.privacy = status::privacy();
        let Some(mut look) = self.look.clone() else {
            return self.refresh(gfx);
        };
        look.status = self.status;
        self.apply_look(gfx, look)
    }

    pub fn tick(&mut self, gfx: &Gfx) -> Result<()> {
        self.update_status();
        self.watch_network();
        let audio_changed = self
            .audio
            .as_ref()
            .is_some_and(AudioWatch::take_default_changed);
        let retry_due = Instant::now() >= self.accessory_retry_at
            && self.accessories.as_ref().is_none_or(|monitor| {
                monitor.snapshot().state == muelle_shell::accessories::State::Unavailable
            });
        if self.accessories_enabled
            && audio_changed
            && let Some(monitor) = &self.accessories
        {
            monitor.audio_changed();
        }
        if self.accessories_enabled && retry_due {
            self.restart_accessories(gfx)?;
        }
        self.schedule_next_minute();
        self.refresh(gfx)
    }

    /// Ordinary audio notifications do not requery network, registry, providers
    /// or clock. Route changes only notify the accessory worker, preserving USB
    /// readings, discovery watchers and their query rate limits.
    pub fn audio_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let volume = self.audio.as_mut().and_then(AudioWatch::volume);
        if self
            .audio
            .as_ref()
            .is_some_and(AudioWatch::take_default_changed)
            && self.accessories_enabled
            && let Some(monitor) = &self.accessories
        {
            monitor.audio_changed();
        }
        self.apply_volume_reading(gfx, volume)
    }

    fn apply_volume_reading(&mut self, gfx: &Gfx, volume: Option<Volume>) -> Result<()> {
        self.status.volume = volume;
        if let Some(look) = &self.look
            && same_volume_indicator(look.status.volume, volume)
        {
            if let Some(volume) = volume
                && let Some(controls) = &mut self.volume_controls
            {
                controls.paint(gfx, self.volume_target.unwrap_or(volume.percent))?;
            }
            if let Some(look) = &mut self.look {
                look.status.volume = volume;
            }
            return Ok(());
        }
        // Availability, mute and speaker-glyph changes affect layout, but do
        // not justify a new provider/process or system-status scan either.
        let Some(mut look) = self.look.clone() else {
            return self.refresh(gfx);
        };
        look.status.volume = volume;
        self.apply_look(gfx, look)
    }

    pub fn bluetooth_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let on = self
            .bluetooth
            .as_ref()
            .is_some_and(bluetooth::Monitor::is_on);
        self.status.bluetooth_on = on;
        let Some(mut look) = self.look.clone() else {
            return self.refresh(gfx);
        };
        if look.status.bluetooth_on == on {
            return Ok(());
        }
        look.status.bluetooth_on = on;
        self.apply_look(gfx, look)
    }

    fn update_status(&mut self) {
        self.status = Status {
            bluetooth_on: self
                .bluetooth
                .as_ref()
                .is_some_and(bluetooth::Monitor::is_on),
            network: status::network(),
            volume: self.audio.as_mut().and_then(AudioWatch::volume),
            buttons: status::taskbar_buttons(),
            privacy: status::privacy(),
            battery_percentage: status::battery_percentage_enabled(),
        };
    }

    /// One wake-up per minute, aligned to the minute, instead of polling.
    fn schedule_next_minute(&self) {
        // SAFETY: Read-only query, then a timer on our own window (setting an
        // existing timer id replaces it).
        unsafe {
            let now: SYSTEMTIME = GetLocalTime();
            let elapsed = u32::from(now.wSecond) * 1000 + u32::from(now.wMilliseconds);
            SetTimer(
                Some(self.hwnd),
                CLOCK_TIMER,
                60_000 - elapsed.min(59_900) + 50,
                None,
            );
        }
    }

    pub fn tray_changed(&mut self, gfx: &Gfx, registry: bool) -> Result<()> {
        if registry {
            if let Some(watch) = &mut self.tray_registry {
                watch.arm();
            }
            if let Some(tray) = &self.tray {
                tray.refresh();
            }
            return Ok(());
        }
        if let Some(mut look) = self.look.clone() {
            look.tray = self
                .tray
                .as_ref()
                .map_or_else(tray::Snapshot::default, tray::Watch::snapshot);
            self.apply_look(gfx, look)?;
        }
        Ok(())
    }

    pub fn tray_context(&self, x: f32, y: f32) {
        if y < 0.0 || y >= HEIGHT * self.look.as_ref().map_or(1.0, |look| look.scale) {
            return;
        }
        if let Some((_, _, Action::TrayIcon(id))) = self
            .zones
            .iter()
            .find(|(left, right, _)| x >= *left && x < *right)
            && let Some(tray) = &self.tray
        {
            tray.invoke(*id, true);
        }
    }

    /// What a click on the player's artwork, title or artist opens.
    pub fn playing_at(&self, x: f32, y: f32) -> Option<PlayingClick> {
        if self.output_menu.is_some() || self.panel_closing.is_some() {
            return None; // The click closes the menu, or came too late.
        }
        let hit = self.island_hits.iter().find(|hit| hit.at(x, y))?;
        let track = self.look.as_ref()?.track.as_ref()?;
        let artist = match hit.action {
            IslandAction::OpenPlaying => None,
            IslandAction::OpenArtist => Some(track.artist.trim().to_owned()),
            _ => return None,
        };
        Some(PlayingClick {
            source: track.source.clone(),
            title: track.title.clone(),
            artist,
        })
    }

    pub fn click(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        let action = self
            .island_hits
            .iter()
            .find(|hit| hit.at(x, y))
            .map(|hit| hit.action);
        // With the output menu open, a click anywhere else only closes it.
        if self.output_menu.is_some()
            && !matches!(
                action,
                Some(IslandAction::Output | IslandAction::ChooseOutput(_))
            )
        {
            self.output_menu = None;
            return self.refresh(gfx);
        }
        if let Some(action) = action {
            match action {
                IslandAction::Toggle(island) => {
                    // A click while it shrinks back opens it again.
                    let was = if self.cancel_panel_close() {
                        None
                    } else {
                        self.panel
                    };
                    if was == Some(island) {
                        return self.dismiss_island(gfx);
                    }
                    self.timer_open = false;
                    self.panel = toggle_panel(was, island);
                    self.panel_pop =
                        self.panel.is_some() && self.panel != was && system::animations_enabled();
                    if self.panel.is_some() {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: self.hwnd,
                            dwHoverTime: 0,
                        };
                        // SAFETY: `track` describes our live window.
                        unsafe { TrackMouseEvent(&mut track)? };
                    }
                }
                IslandAction::Refresh => {
                    if let Some(usage) = &mut self.usage {
                        usage.refresh(true);
                    }
                }
                IslandAction::Media(control) => {
                    if matches!(control, MediaControl::Previous | MediaControl::Next) {
                        self.cancel_progress();
                    }
                    // The control answers the press at once, as on iOS.
                    self.player_motion.bump = Some((control, Instant::now()));
                    let scale = self.player_motion.scale;
                    self.player_motion
                        .bump_control(&gfx.compositor, control, 0.0, scale)?;
                    if let Some(media) = &self.media
                        && let Some(track) = self.look.as_ref().and_then(|look| look.track.as_ref())
                    {
                        media.send(track, control);
                    }
                    return self.progress_tick(gfx);
                }
                IslandAction::Player(id) => {
                    // Slide towards the dot chosen, as the wheel would.
                    let track = self.look.as_ref().and_then(|look| look.track.as_ref());
                    if let Some(track) = track
                        && track.player != id
                    {
                        let place =
                            |which| track.players.iter().position(|player| player.id == which);
                        let direction = if place(id) > place(track.player) {
                            1.0
                        } else {
                            -1.0
                        };
                        let from = track.player;
                        self.player_motion.start_slide(direction, from)?;
                    }
                    self.cancel_progress();
                    if let Some(media) = &self.media {
                        media.select(id);
                    }
                    return Ok(());
                }
                IslandAction::Output => return self.toggle_output_menu(gfx),
                IslandAction::TuckLyrics(away) => {
                    lyrics::tuck(away);
                    self.live_hover = false;
                    return self.refresh(gfx);
                }
                IslandAction::NudgeLyrics(by) => {
                    if let Some(view) = &mut self.lyrics_view {
                        view.sheet.nudge(by);
                        view.paint_shift(gfx)?;
                    }
                    return self.lyrics_tick(gfx);
                }
                IslandAction::ChooseOutput(index) => return self.choose_output(gfx, index),
                // Handled on press/drag.
                IslandAction::Volume(_) | IslandAction::Seek(_) => return Ok(()),
                // Handled by the app, which knows the windows (`playing_at`).
                IslandAction::OpenPlaying | IslandAction::OpenArtist => return Ok(()),
                IslandAction::Mute => {
                    if let Some(audio) = &mut self.audio {
                        audio.toggle_mute()?;
                    }
                    return self.audio_changed(gfx);
                }
                IslandAction::ScrollUsage(direction) => {
                    self.scroll_usage(f32::from(direction) * 72.0)?;
                    return Ok(());
                }
            }
            let refreshed = self.refresh(gfx);
            // Only the build for this click may pop; never a later one.
            self.panel_pop = false;
            refreshed?;
            if matches!(action, IslandAction::Toggle(Island::Music)) && self.mirror.is_none() {
                self.focus_music();
            }
            return Ok(());
        }
        if y >= (self.bounds.bottom - self.bounds.top) as f32 {
            return Ok(());
        }
        let zone = |zones: &[(f32, f32, Action)]| {
            zones
                .iter()
                .copied()
                .find(|(left, right, _)| x >= *left && x < *right)
        };
        if let Some((_, _, Action::Timer(press))) = zone(&self.zones) {
            return self.press_timer(gfx, press);
        }
        // A second click on the speaker closes its slider, as macOS does.
        let volume_was_open = self.panel == Some(Island::Volume);
        self.dismiss_island(gfx)?;
        let hit = zone(&self.zones);
        match hit.map(|(_, _, action)| action) {
            Some(Action::TrayIcon(id)) => {
                if let Some(tray) = &self.tray {
                    tray.invoke(id, false);
                }
            }
            Some(Action::AccessoryIndicator) => {}
            // Handled by the app (`control_center_anchor`).
            Some(Action::QuickSettings) => {}
            Some(Action::Caffeine) => {
                if let Err(error) = caffeine::set(!caffeine::is_on()) {
                    muelle_shell::log::line(&format!("cafeína: {error}"));
                }
                return self.refresh(gfx);
            }
            Some(Action::Timer(_)) => {} // Handled above.
            Some(Action::Notifications) => launcher::open_notifications(),
            Some(Action::Clock) => match &self.clock_target {
                // A target that no longer opens (an uninstalled app) falls
                // back to what the clock always opened.
                Some(target) if launcher::open(target).is_ok() => {}
                _ => launcher::open_notifications(),
            },
            Some(Action::Power) => launcher::open_power_settings(),
            Some(Action::Network) => launcher::open_network_list(),
            // Without an output device there is nothing to slide: Windows'
            // own sound page says why.
            Some(Action::Sound) if self.status.volume.is_none() => launcher::open_sound(),
            Some(Action::Sound) => {
                if !volume_was_open {
                    self.open_volume_panel(gfx)?;
                }
            }
            Some(Action::Search) => launcher::open_search(),
            Some(Action::TaskView) => launcher::open_task_view(),
            Some(Action::Widgets) => launcher::open_widgets(),
            Some(Action::Bluetooth) => launcher::open_bluetooth(),
            Some(Action::SystemMonitor) => {
                let _ = launcher::open("taskmgr.exe");
            }
            // The same (`app_tray_anchor`).
            Some(Action::HiddenIcons) => {}
            Some(Action::InputLanguage) => {} // Opened outside the app borrow.
            // Windows' own pages list which apps use each device.
            Some(Action::Microphone) => {
                let _ = launcher::open("ms-settings:privacy-microphone");
            }
            Some(Action::Camera) => {
                let _ = launcher::open("ms-settings:privacy-webcam");
            }
            None => {}
        }
        Ok(())
    }

    /// What the open output menu shows, for the look.
    fn output_rows(&self) -> Option<Vec<(String, bool)>> {
        self.output_menu.as_ref().map(|outputs| {
            outputs
                .iter()
                .map(|output| (output.name.clone(), output.default))
                .collect()
        })
    }

    /// Opens the output menu under the player, or closes it.
    fn toggle_output_menu(&mut self, gfx: &Gfx) -> Result<()> {
        if self.output_menu.take().is_none() {
            // Read now, so a change in Settings applies at the next open.
            let hidden = muelle_config::load(&muelle_config::default_path())
                .ok()
                .flatten()
                .map(|config| config.menu_bar_hidden_outputs)
                .unwrap_or_default();
            // The one playing now always shows, even if hidden in Settings.
            self.output_menu = Some(
                muelle_shell::audio_outputs::list()
                    .into_iter()
                    .filter(|output| output.default || !hidden.contains(&output.id))
                    .collect(),
            );
            self.output_menu_opened = Some(Instant::now());
        }
        self.refresh(gfx)
    }

    /// A row of the output menu: an output to play to, or (`u8::MAX`)
    /// Windows' Sound settings. The menu then closes, as on iOS.
    fn choose_output(&mut self, gfx: &Gfx, index: u8) -> Result<()> {
        let chosen = self
            .output_menu
            .take()
            .and_then(|outputs| outputs.into_iter().nth(usize::from(index)));
        let open_settings = || {
            let _ = launcher::open("ms-settings:sound");
        };
        match chosen {
            None if index == u8::MAX => open_settings(),
            Some(output) if !output.default => {
                if let Err(error) = muelle_shell::audio_outputs::set_default(&output.id) {
                    // Windows refused (or no longer offers) switching outputs.
                    muelle_shell::log::line(&format!("cambiar salida de audio: {error}"));
                    open_settings();
                }
            }
            _ => {}
        }
        self.refresh(gfx)
    }

    pub fn input_switcher_anchor(&self, x: f32, y: f32) -> Option<POINT> {
        self.menu_anchor(Action::InputLanguage, x, y)
    }

    /// Where the Caffeine button's menu opens, if (x, y) is on the button.
    /// Its words and any open panel make room.
    pub fn caffeine_menu_anchor(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<Option<POINT>> {
        let anchor = self.menu_anchor(Action::Caffeine, x, y);
        if anchor.is_some() {
            self.dismiss_island(gfx)?;
            self.hover_tip(gfx, -1.0, -1.0)?;
        }
        Ok(anchor)
    }

    /// Where the control center opens, if (x, y) is on its icon: the bar's
    /// lower edge under it. The bar's own words and panels make room.
    pub fn control_center_anchor(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<Option<POINT>> {
        let anchor = self.menu_anchor(Action::QuickSettings, x, y);
        if anchor.is_some() {
            self.dismiss_island(gfx)?;
            self.hover_tip(gfx, -1.0, -1.0)?;
        }
        let edge = self.bounds.bottom;
        Ok(anchor.map(|at| POINT { y: edge, ..at }))
    }

    /// Where the app tray opens, if (x, y) is on its arrow: as above.
    pub fn app_tray_anchor(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<Option<POINT>> {
        let anchor = self.menu_anchor(Action::HiddenIcons, x, y);
        if anchor.is_some() {
            self.dismiss_island(gfx)?;
            self.hover_tip(gfx, -1.0, -1.0)?;
        }
        let edge = self.bounds.bottom;
        Ok(anchor.map(|at| POINT { y: edge, ..at }))
    }

    /// Under the item for `wanted`, if (x, y) is on it.
    fn menu_anchor(&self, wanted: Action, x: f32, y: f32) -> Option<POINT> {
        if y < 0.0 || y >= (self.bounds.bottom - self.bounds.top) as f32 {
            return None;
        }
        self.zones
            .iter()
            .find(|(left, right, action)| x >= *left && x < *right && *action == wanted)
            .map(|(left, right, _)| POINT {
                x: self.bounds.left + ((left + right) * 0.5) as i32,
                y: self.bounds.bottom + 6,
            })
    }

    /// Renew the host sample without rebuilding an open island or its controls.
    pub fn refresh_backdrops(&self, gfx: &Gfx) -> Result<()> {
        gfx.refresh_backdrops(&self.surface)?;
        Ok(())
    }

    /// Redraws the bar if anything it shows has changed.
    pub fn refresh(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(mirror) = &self.mirror {
            return match mirror.source.clone() {
                Some(mut look) => {
                    look.panel = self.panel;
                    look.outputs = self.output_rows();
                    self.apply_look(gfx, look)
                }
                None => Ok(()),
            };
        }
        let Some(monitor) = system::primary_monitor() else {
            return Ok(());
        };
        let active_providers = if self.usage.is_some() {
            usage::active_providers()
        } else {
            ActiveProviders::default()
        };
        let track = self.media.as_ref().and_then(media::Watch::snapshot);
        self.panel = available_panel(
            self.panel,
            track.is_some(),
            active_providers.any(),
            self.status.volume.is_some(),
        );
        if !active_providers.any() {
            if let Some(usage) = &mut self.usage {
                usage.mark_inactive();
            }
        } else if self.visible
            && (!self.auto_hide || self.revealed)
            && let Some(usage) = &mut self.usage
        {
            usage.refresh(false);
        }
        let appearance = appearance::menu_bar();
        let look = Look {
            tray: self
                .tray
                .as_ref()
                .map_or_else(tray::Snapshot::default, tray::Watch::snapshot),
            accessories: self.accessories.as_ref().map_or([None, None], |monitor| {
                accessory_readings(&monitor.snapshot())
            }),
            monitor: self.monitor_lines(),
            language: strings::language(),
            screen: monitor.screen,
            scale: monitor.scale,
            material: appearance.material,
            light: appearance.light,
            glass: appearance.glass,
            transparency: appearance.transparency,
            app_name: self.app_name.clone(),
            dim_app: !self.mirrors.is_empty()
                && self
                    .active_display
                    .is_some_and(|display| display != monitor.screen),
            clock: system::clock_text(),
            input: system::input_language(),
            battery: system::battery(),
            status: self.status,
            widgets: self.widgets,
            usage: self
                .usage
                .as_ref()
                .map_or_else(Snapshot::default, UsageMonitor::snapshot),
            usage_enabled: self.usage.is_some() && active_providers.any(),
            active_providers,
            panel: self.panel,
            usage_refreshing: self.usage.as_ref().is_some_and(UsageMonitor::is_refreshing),
            lyrics: self.lyrics_of(track.as_ref()),
            lyrics_tucked: lyrics::tucked(),
            awake: caffeine::is_on(),
            timer: self.timer_face(),
            track,
            outputs: self.output_rows(),
        };
        self.apply_look(gfx, look)
    }

    /// Samples only while the monitor is on and the bar shows; a hidden or
    /// auto-hidden bar costs nothing (issue #64).
    fn sync_monitor(&mut self, shown: bool) {
        // A copy shows the primary bar's readings.
        let wanted = self.widgets.system_monitor && shown && self.mirror.is_none();
        if wanted == self.monitor.is_some() {
            return;
        }
        if wanted {
            let mut sampler = muelle_shell::monitor::Sampler::default();
            // Memory reads at once; CPU and network keep their last values
            // until the first sample, half a second later.
            self.monitor_reading.memory = sampler.sample().memory;
            self.monitor = Some(sampler);
            // SAFETY: A timer on our own window.
            unsafe {
                SetTimer(Some(self.hwnd), MONITOR_TIMER, MONITOR_FIRST_MS, None);
            }
        } else {
            self.monitor = None;
            // SAFETY: A timer on our own window.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), MONITOR_TIMER);
            }
        }
    }

    /// A new sample of the system monitor; redraws if what it shows changed.
    pub fn monitor_tick(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(sampler) = &mut self.monitor else {
            return Ok(());
        };
        self.monitor_reading = sampler.sample();
        // SAFETY: A timer on our own window; after the first sample, the
        // regular interval.
        unsafe {
            SetTimer(Some(self.hwnd), MONITOR_TIMER, MONITOR_EVERY_MS, None);
        }
        let Some(mut look) = self.look.clone() else {
            return self.refresh(gfx);
        };
        look.monitor = self.monitor_lines();
        self.apply_look(gfx, look)
    }

    /// CPU and memory, then upload and download, as the bar shows them.
    fn monitor_lines(&self) -> Option<[String; 4]> {
        if !self.widgets.system_monitor {
            return None;
        }
        let reading = self.monitor_reading;
        let comma = matches!(
            strings::language(),
            Language::Es | Language::Fr | Language::Pt
        );
        let share = |label: &str, value: Option<u8>| {
            value.map_or_else(|| format!("{label} —"), |value| format!("{label} {value}%"))
        };
        let speed = |arrow: char, value: Option<u64>| {
            value.map_or_else(
                || format!("{arrow} —"),
                |value| {
                    format!(
                        "{arrow} {}",
                        muelle_shell::monitor::format_rate(value, comma)
                    )
                },
            )
        };
        Some([
            share("CPU", reading.cpu),
            share("RAM", reading.memory),
            speed('↑', reading.up),
            speed('↓', reading.down),
        ])
    }

    /// Track changes only need to update the contents of the island.
    pub fn media_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(mut look) = self.look.clone() else {
            return self.refresh(gfx);
        };
        let track = self.media.as_ref().and_then(media::Watch::snapshot);
        let timeline_only = look
            .track
            .as_ref()
            .zip(track.as_ref())
            .is_some_and(|(old, new)| {
                old.same_content(new) && old.timeline.is_some() == new.timeline.is_some()
            });
        let lyrics = self.lyrics_of(track.as_ref());
        let timeline_only = timeline_only && lyrics == look.lyrics;
        look.lyrics = lyrics;
        look.track = track;
        if timeline_only {
            // The copies keep the same clock.
            for index in 0..self.mirrors.len() {
                let track = look.track.clone();
                self.lend(index, |bar| {
                    if let Some(source) = bar.mirror.as_mut().and_then(|m| m.source.as_mut()) {
                        source.track = track.clone();
                    }
                    if let Some(look) = &mut bar.look {
                        look.track = track;
                    }
                    bar.progress_tick(gfx)
                })?;
            }
            self.look = Some(look);
            return self.progress_tick(gfx);
        }
        self.panel = available_panel(
            self.panel,
            look.track.is_some(),
            look.usage_enabled,
            look.status.volume.is_some(),
        );
        look.panel = self.panel;
        self.apply_look(gfx, look)
    }

    fn apply_look(&mut self, gfx: &Gfx, mut look: Look) -> Result<()> {
        look.lyrics_tucked = lyrics::tucked();
        look.awake = caffeine::is_on();
        look.timer = self.timer_face();
        if self
            .look
            .as_ref()
            .is_some_and(|old| old.lyrics_tucked != look.lyrics_tucked)
        {
            self.live_tuck = system::animations_enabled().then(Instant::now);
        }
        look.active_providers = look.usage.visible_providers(look.active_providers);
        look.usage_enabled &= look.active_providers.any();
        self.panel = available_panel(
            look.panel,
            look.track.is_some(),
            look.usage_enabled,
            look.status.volume.is_some(),
        );
        look.panel = self.panel;
        if look.panel != Some(Island::Usage) {
            self.usage_scroll = 0.0;
        }
        let moved = self
            .look
            .as_ref()
            .is_some_and(|old| old.screen != look.screen || old.scale != look.scale);
        if !matches!(look.panel, Some(Island::Music | Island::Volume)) || moved {
            self.release_volume(None)?;
        }
        if look.panel != Some(Island::Music)
            || moved
            || self.seek_gesture.as_ref().is_some_and(|gesture| {
                look.track
                    .as_ref()
                    .is_none_or(|track| !track.same_seek_target(&gesture.track))
            })
        {
            self.cancel_progress();
        }
        if self.look.as_ref() == Some(&look) {
            // It may have been hidden while the timer went on.
            self.write_time(gfx)?;
            self.sync_mirrors(gfx);
            return Ok(());
        }
        let moment = self
            .look
            .as_ref()
            .and_then(|old| usage_moment(&old.usage, &look.usage, &look.active_providers));
        self.build(gfx, &look)?;
        // A crowded bar can have no room even for a compact trigger. Do not
        // keep a ghost popup that reappears by itself when space returns.
        if look.panel.is_some() && self.panel_span.width() <= 0.0 {
            self.panel = None;
            look.panel = None;
            self.build(gfx, &look)?;
        }
        self.look = Some(look);
        self.sync_mirrors(gfx);
        self.progress_tick(gfx)?;
        if let Some((provider, act)) = moment
            && let Some(&(_, x)) = self.usage_anchors.iter().find(|(p, _)| *p == provider)
        {
            self.cue = Some((act, x));
        }
        Ok(())
    }

    /// A moment worth the crab, found by the last update: the act and the
    /// screen x of the provider in the island. Taken once.
    /// The moment waiting for the mascot, with the point under the bar
    /// where it happens, or `None` when the bar does not show now.
    pub fn take_cue(&mut self) -> Option<(mascot::Act, Option<POINT>)> {
        let (act, x) = self.cue.take()?;
        Some((
            act,
            self.shown().then_some(POINT {
                x,
                y: self.bounds.bottom,
            }),
        ))
    }

    /// Whether the bar is on screen now.
    /// Where the mascot can walk in the bar now, with the bar's scale: the
    /// primary bar's free stretch while it shows, with no popup open.
    pub fn walkway(&self) -> Option<(RECT, f32)> {
        let look = self.look.as_ref()?;
        (self.mirror.is_none()
            && self.shown()
            && self.hide_until.is_none()
            && self.panel.is_none()
            && self.walk_span.width() > 0.0)
            .then(|| {
                (
                    RECT {
                        left: self.bounds.left + self.walk_span.left as i32,
                        top: self.bounds.top,
                        right: self.bounds.left + self.walk_span.right as i32,
                        bottom: self.bounds.bottom,
                    },
                    look.scale,
                )
            })
    }

    /// The bar's window: what keeps the mascot above it while it walks there.
    pub fn window(&self) -> HWND {
        self.hwnd
    }

    fn shown(&self) -> bool {
        self.visible && (!self.auto_hide || self.revealed)
    }

    /// The point under a status icon, while the bar shows: its centre and
    /// the bar's bottom edge, in screen pixels.
    fn anchor(&self, item: Action) -> Option<POINT> {
        if !self.shown() {
            return None;
        }
        let (left, right, _) = self.zones.iter().find(|(_, _, action)| *action == item)?;
        Some(POINT {
            x: self.bounds.left + ((left + right) / 2.0) as i32,
            y: self.bounds.bottom,
        })
    }

    /// Under the battery icon, for the battery's moments.
    pub fn battery_anchor(&self) -> Option<POINT> {
        self.anchor(Action::Power)
    }

    /// The network lost for a few seconds, or back after that: a moment
    /// under the network icon (see `take_cue`). Brief drops say nothing;
    /// the first reading is only the starting point.
    fn watch_network(&mut self) {
        let online = !matches!(self.status.network, Network::Offline);
        let before = self.online.replace(online);
        if online {
            if self.offline_told {
                self.network_cue(mascot::Act::Online);
            }
            self.offline_since = None;
            self.offline_told = false;
            // SAFETY: A timer on our own window.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), NETWORK_TIMER);
            }
            return;
        }
        if before == Some(true) {
            self.offline_since = Some(Instant::now());
            // Fires a tick, which reads the network again.
            // SAFETY: A timer on our own window.
            unsafe {
                SetTimer(
                    Some(self.hwnd),
                    NETWORK_TIMER,
                    OFFLINE_GRACE.as_millis() as u32,
                    None,
                );
            }
        } else if !self.offline_told
            && self
                .offline_since
                .is_some_and(|since| since.elapsed() + Duration::from_millis(250) >= OFFLINE_GRACE)
        {
            self.offline_told = true;
            // SAFETY: A timer on our own window.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), NETWORK_TIMER);
            }
            self.network_cue(mascot::Act::Offline);
        }
    }

    fn network_cue(&mut self, act: mascot::Act) {
        let x = self
            .zones
            .iter()
            .find(|(_, _, action)| *action == Action::Network)
            .map_or(
                self.bounds.left + (self.bounds.right - self.bounds.left) / 2,
                |(left, right, _)| self.bounds.left + ((left + right) / 2.0) as i32,
            );
        self.cue = Some((act, x));
    }

    fn build(&mut self, gfx: &Gfx, look: &Look) -> Result<()> {
        // Set again if this build draws a notch panel, or the player.
        self.morph = None;
        self.player_switch_area = None;
        self.volume_area = None;
        self.output_hover = None;
        if look.panel != Some(Island::Music) {
            // Opened again later, the player starts afresh.
            self.player_motion = PlayerMotion::default();
            self.output_menu = None;
        }
        let c = &gfx.compositor;
        let scale = look.scale;
        let px = |logical: f32| (logical * scale).round();
        let screen = look.screen;
        let (width, height) = ((screen.right - screen.left) as f32, px(HEIGHT));
        let panel_bottom = height + px(PANEL_GAP) + px(look.panel_extent());
        let visual_height = if look.panel.is_some() {
            panel_bottom + px(PANEL_SHADOW_MARGIN)
        } else {
            height
        };
        let ink = if look.light { Ink::Dark } else { Ink::Light };

        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 {
            X: width,
            Y: visual_height,
        })?;
        let layers = root.Children()?;
        // Without transparency the bar is solid, as macOS draws it with
        // "Reduce transparency".
        let fills = Theme::for_bar(appearance::Look {
            material: look.material,
            light: look.light,
            glass: look.glass,
            transparency: look.transparency,
        })
        .fills(gfx)?;
        for brush in &fills {
            let fill = c.CreateSpriteVisual()?;
            fill.SetSize(Vector2 {
                X: width,
                Y: height,
            })?;
            fill.SetBrush(brush)?;
            layers.InsertAtTop(&fill)?;
        }

        let place = |layers: &windows::UI::Composition::VisualCollection,
                     item: &LabelBrush,
                     left: f32|
         -> Result<SpriteVisual> {
            let visual = c.CreateSpriteVisual()?;
            visual.SetSize(Vector2 {
                X: item.width,
                Y: item.height,
            })?;
            visual.SetOffset(Vector3 {
                X: left.round(),
                Y: ((height - item.height) / 2.0).round(),
                Z: 0.0,
            })?;
            visual.SetBrush(&item.brush)?;
            layers.InsertAtTop(&visual)?;
            Ok(visual)
        };

        self.zones.clear();
        let mut left_end = px(SIDE_MARGIN);
        let slop = px(HIT_SLOP);
        // Together, so that they can make way for the timer.
        let name_side = c.CreateContainerVisual()?;
        name_side.SetSize(Vector2::new(width, height))?;
        layers.InsertAtTop(&name_side)?;
        let names = name_side.Children()?;
        if !look.app_name.is_empty() {
            let name = gfx.text_brush_fitted(
                &look.app_name,
                scale,
                13.0,
                true,
                ink,
                px(220.0).min(width * 0.22),
            )?;
            let visual = place(&names, &name, px(SIDE_MARGIN))?;
            if look.dim_app {
                visual.SetOpacity(0.45)?;
            }
            left_end += name.width;
        }

        if let Some(lines) = &look.monitor {
            let brushes = lines
                .iter()
                .map(|line| gfx.text_brush_sized(line, scale, MONITOR_FONT, false, ink))
                .collect::<Result<Vec<_>>>()?;
            if self.monitor_widths.0 != scale {
                self.monitor_widths = (scale, [0.0; 2]);
            }
            for (column, pair) in brushes.chunks(2).enumerate() {
                let widest = pair.iter().map(|brush| brush.width).fold(0.0, f32::max);
                self.monitor_widths.1[column] = self.monitor_widths.1[column].max(widest);
            }
            let widths = self.monitor_widths.1;
            let zone_left = left_end + px(ITEM_GAP);
            let mut left = zone_left;
            for column in 0..2 {
                for (row, brush) in brushes[column * 2..column * 2 + 2].iter().enumerate() {
                    let top = if row == 0 {
                        height / 2.0 - brush.height + px(MONITOR_TUCK)
                    } else {
                        height / 2.0 - px(MONITOR_TUCK)
                    };
                    let visual = c.CreateSpriteVisual()?;
                    visual.SetSize(Vector2 {
                        X: brush.width,
                        Y: brush.height,
                    })?;
                    visual.SetOffset(Vector3 {
                        X: left.round(),
                        Y: top.round(),
                        Z: 0.0,
                    })?;
                    visual.SetBrush(&brush.brush)?;
                    names.InsertAtTop(&visual)?;
                }
                left += widths[column];
                if column == 0 {
                    left += px(MONITOR_COLUMN_GAP);
                }
            }
            self.zones
                .push((zone_left - slop, left + slop, Action::SystemMonitor));
            left_end = left + px(ITEM_GAP);
        }

        // Right side, from the edge inward.
        let mut right = width - px(SIDE_MARGIN);
        let status = look.status;
        let symbol = |layers: &[(char, f32)]| gfx.glyph_brush(layers, scale, ink);
        let mut items: Vec<(LabelBrush, Action)> = Vec::new();
        // The notification bell, when chosen, takes the very end of the bar.
        if look.widgets.notifications {
            items.push((
                symbol(&[(glyph::NOTIFICATIONS, 1.0)])?,
                Action::Notifications,
            ));
        }
        items.push((
            gfx.text_brush(&look.clock, scale, false, ink)?,
            Action::Clock,
        ));
        items.push((gfx.control_center_brush(scale, ink)?, Action::QuickSettings));
        // Privacy indicators, as the Windows tray shows them: something is
        // using the microphone or camera right now.
        let privacy = status.privacy;
        for (on, glyph, action) in [
            (privacy.microphone, glyph::MICROPHONE, Action::Microphone),
            (privacy.camera, glyph::CAMERA, Action::Camera),
        ] {
            if on {
                items.push((symbol(&[(glyph, 1.0)])?, action));
            }
        }
        if status.buttons.search {
            items.push((symbol(&[(glyph::SEARCH, 1.0)])?, Action::Search));
        }
        if status.bluetooth_on {
            items.push((symbol(&[(glyph::BLUETOOTH, 1.0)])?, Action::Bluetooth));
        }
        // The control center already opens all of quick settings: the network
        // icon goes straight to the list of networks (issue #55).
        match status.network {
            Network::Wifi { bars, has_internet } => {
                items.push((
                    gfx.wifi_brush(bars, has_internet, scale, ink)?,
                    Action::Network,
                ));
            }
            Network::Ethernet => {
                items.push((symbol(&[(glyph::ETHERNET, 1.0)])?, Action::Network));
            }
            Network::Offline => {
                items.push((symbol(&[(glyph::OFFLINE, 1.0)])?, Action::Network));
            }
        }
        if let Some(volume) = status.volume {
            let speaker = if volume.muted {
                glyph::MUTE
            } else {
                glyph::VOLUME[usize::from(volume.level.min(3))]
            };
            items.push((symbol(&[(speaker, 1.0)])?, Action::Sound));
        }
        let mut battery_label = None;
        if let Some(battery) = look.battery {
            if status.battery_percentage {
                battery_label = Some((
                    items.len(),
                    gfx.text_brush(&format!("{}%", battery.percent), scale, false, ink)?,
                ));
            }
            items.push((
                gfx.battery_brush(battery.percent, battery.charging, battery.saver, scale, ink)?,
                Action::Power,
            ));
        }
        let mut accessory_labels = Vec::new();
        for device in look.accessories.into_iter().flatten().rev() {
            let value = device
                .percent
                .map_or_else(|| "—".to_owned(), |percent| format!("{percent}%"));
            accessory_labels.push((items.len(), gfx.text_brush(&value, scale, false, ink)?));
            let icon = match device.kind {
                AccessoryKind::Mouse => glyph::MOUSE,
                AccessoryKind::Headset => glyph::HEADSET,
            };
            items.push((symbol(&[(icon, 1.0)])?, Action::AccessoryIndicator));
        }
        if let Some(language) = &look.input {
            items.push((
                gfx.text_brush(language, scale, false, ink)?,
                Action::InputLanguage,
            ));
        }
        for icon in look.tray.icons().iter().rev() {
            let side = px(16.0);
            items.push((
                LabelBrush {
                    brush: gfx.icon_brush(&icon.image, side as u32)?,
                    width: side,
                    height: side,
                },
                Action::TrayIcon(icon.id),
            ));
        }
        // The notification area (antivirus, OneDrive, apps in the background)
        // lives only in the hidden taskbar; this arrow opens its flyout.
        items.push((symbol(&[(glyph::HIDDEN_ICONS, 1.0)])?, Action::HiddenIcons));
        if status.buttons.task_view {
            items.push((symbol(&[(glyph::TASK_VIEW, 1.0)])?, Action::TaskView));
        }
        if status.buttons.widgets {
            items.push((symbol(&[(glyph::WIDGETS, 1.0)])?, Action::Widgets));
        }
        // Only the work timer is further left: it needs the room to grow.
        items.push((gfx.carafe_brush(look.awake, scale, ink)?, Action::Caffeine));
        let mut speaker = None;
        for (index, (item, action)) in items.iter().enumerate() {
            let zone_right = right;
            if let Some((_, label)) = battery_label
                .iter()
                .chain(accessory_labels.iter())
                .find(|(item_index, _)| *item_index == index)
            {
                right -= label.width;
                place(&layers, label, right)?;
                right -= px(6.0);
            }
            let left = right - item.width;
            place(&layers, item, left)?;
            if *action == Action::Sound {
                speaker = Some((left, left + item.width));
            }
            // The battery icon and its percentage form one control.
            // Accessory readings are passive status indicators, not controls.
            if *action != Action::AccessoryIndicator {
                self.zones.push((left - slop, zone_right + slop, *action));
            }
            right = left - px(ITEM_GAP);
        }

        self.island_hits.clear();
        self.artist_link = None;
        self.volume_controls = None;
        self.progress_controls = None;
        self.lyrics_view = None;
        self.live_line = None;
        self.live_span = Span::default();
        self.usage_viewport = None;
        let island_end = std::mem::take(&mut self.triggers_span).right;
        self.panel_span = Span::default();
        let motion = self.timer_moving_since();
        let timer = self.draw_timer(gfx, look, &layers, (width, height), left_end, right)?;
        if timer.fit.over_name {
            name_side.SetOpacity(0.0)?;
            self.zones
                .retain(|(_, _, action)| *action != Action::SystemMonitor);
        }
        right = timer.room_end;
        // The island and what is beside it move as one when they make way.
        let aside = c.CreateContainerVisual()?;
        aside.SetSize(Vector2::new(width, visual_height))?;
        layers.InsertAtTop(&aside)?;
        self.draw_island(
            gfx,
            look,
            &aside.Children()?,
            width,
            height,
            left_end,
            right,
        )?;
        if self.triggers_span.width() > 0.0 {
            // Only as it sets off is there a way to go from the last place.
            let before = (island_end > 0.0 && self.timer_just_moved(motion)).then_some(island_end);
            self.glide_island(c, &aside, before, left_end)?;
        }
        // The free stretches either side of the island, or the whole middle
        // without one: the widest, kept clear of the items, is the mascot's.
        let clear = px(16.0);
        let gaps = if self.triggers_span.width() > 0.0 {
            [
                (
                    left_end,
                    if self.live_span.width() > 0.0 {
                        self.live_span.left
                    } else {
                        self.live_line
                            .as_ref()
                            .map_or(self.triggers_span.left, |live| live.mic_home)
                    },
                ),
                (self.triggers_span.right, right),
            ]
        } else {
            [(left_end, right), (0.0, 0.0)]
        };
        self.walk_span = gaps
            .into_iter()
            .map(|(from, to)| Span {
                left: from + clear,
                right: to - clear,
            })
            .max_by(|a, b| a.width().total_cmp(&b.width()))
            .filter(|span| span.width() >= px(120.0))
            .unwrap_or_default();
        let speaker_zone = speaker.filter(|_| look.panel == Some(Island::Volume));
        self.volume_row_span = Span::default();
        if let Some((left, right)) = speaker_zone
            && look.status.volume.is_some()
        {
            let span = volume_span_under((left + right) / 2.0, width, look.scale);
            let geometry = IslandGeometry::new(span, height + px(PANEL_GAP), look);
            let theme = look.popup_theme();
            let content = popup_surface(
                gfx,
                theme,
                &layers,
                geometry,
                px(look.panel_height()),
                span.width() / 2.0,
            )?;
            self.draw_volume_capsule(gfx, &content, geometry, px(look.panel_height()))?;
            self.panel_span = span;
            self.volume_row_span = Span {
                left: span.left.min(left),
                right: span.right.max(right),
            };
        }
        // While the slider is open, a click on the speaker reaches the bar
        // (to close it) instead of dismissing it first from the hook.
        let (speaker_left, speaker_right) = speaker_zone.unwrap_or_default();
        if let Some(drag) = self.volume_drag {
            let new_span = self.island_hits.iter().find_map(|hit| match hit.action {
                IslandAction::Volume(span) => Some(span),
                _ => None,
            });
            if new_span != Some(drag) {
                self.release_volume(None)?;
            }
        }
        if let Some(gesture) = &self.seek_gesture
            && !self
                .island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Seek(span) if span == gesture.span))
        {
            self.cancel_progress();
        }
        self.surface.SetSize(Vector2 {
            X: width,
            Y: visual_height,
        })?;
        let contents = self.surface.Children()?;
        contents.RemoveAll()?;
        contents.InsertAtTop(&root)?;
        self.visual_height = if self.panel_span.width() > 0.0 {
            visual_height
        } else {
            height
        } as i32;
        self.bounds = RECT {
            bottom: screen.top + height as i32,
            ..screen
        };
        let clickable_height = if self.panel_span.width() > 0.0 {
            panel_bottom
        } else {
            height
        };
        let span = |left: f32, right: f32| (screen.left + left as i32, screen.left + right as i32);
        set_hit_zones(
            self.hwnd.0 as isize,
            Some(HitZones {
                bar_top: screen.top,
                bar_bottom: screen.top + height as i32,
                triggers: {
                    let row = self.island_row_span();
                    span(row.left, row.right)
                },
                panel: span(self.panel_span.left, self.panel_span.right),
                panel_bottom: screen.top + clickable_height as i32,
                speaker: span(speaker_left, speaker_right),
                timer: if self.timer_open {
                    span(self.timer.span.left, self.timer.span.right + slop)
                } else {
                    (0, 0)
                },
            }),
        );
        self.tip = None; // Gone with the rest of what was drawn.
        if self.tip_over && look.panel.is_none() {
            self.show_tip(gfx, look, false)?;
        }
        self.place()
    }

    /// Resting on the Caffeine button says what it does and whether it is on.
    fn hover_tip(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        let over = self.panel.is_none()
            && self.panel_closing.is_none()
            && y >= 0.0
            && y < (self.bounds.bottom - self.bounds.top) as f32
            && self
                .zones
                .iter()
                .find(|(left, right, _)| x >= *left && x < *right)
                .is_some_and(|(_, _, action)| *action == Action::Caffeine);
        if over == self.tip_over {
            return Ok(());
        }
        self.tip_over = over;
        if !over {
            if let Some(tip) = self.tip.take() {
                self.surface.Children()?.Remove(&tip)?;
                self.visual_height = self.bounds.bottom - self.bounds.top;
                self.place()?;
            }
            return Ok(());
        }
        let Some(look) = self.look.take() else {
            return Ok(());
        };
        let shown = self.show_tip(gfx, &look, true);
        self.look = Some(look);
        shown?;
        self.place()?;
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: `track` describes our live window.
        unsafe { TrackMouseEvent(&mut track)? };
        Ok(())
    }

    /// Draws the words under the Caffeine button; the window then has to grow
    /// for them (`place`). `wait`: only after a moment.
    fn show_tip(&mut self, gfx: &Gfx, look: &Look, wait: bool) -> Result<()> {
        let Some((left, right, _)) = self
            .zones
            .iter()
            .find(|(_, _, action)| *action == Action::Caffeine)
        else {
            return Ok(());
        };
        let px = |logical: f32| (logical * look.scale).round();
        let texts = strings::text();
        let text = if look.awake {
            texts.caffeine_on
        } else {
            texts.caffeine_off
        };
        let ink = if look.light { Ink::Dark } else { Ink::Light };
        let label = gfx.text_brush_sized(text, look.scale, TIP_FONT, false, ink)?;
        let (width, height) = (label.width + 2.0 * px(TIP_PADDING), px(TIP_HEIGHT));
        let bar = (
            (look.screen.right - look.screen.left) as f32,
            (self.bounds.bottom - self.bounds.top) as f32,
        );
        let start = ((left + right - width) / 2.0)
            .min(bar.0 - width - px(HIT_SLOP))
            .max(px(HIT_SLOP))
            .round();
        let span = Span {
            left: start,
            right: start + width,
        };
        let c = &gfx.compositor;
        let tip = c.CreateContainerVisual()?;
        let content = popup_surface(
            gfx,
            look.popup_theme(),
            &tip.Children()?,
            IslandGeometry::new(span, bar.1 + px(PANEL_GAP), look),
            height,
            px(7.0),
        )?;
        add_visual(
            c,
            &content,
            &label.brush.cast()?,
            px(TIP_PADDING),
            ((height - label.height) / 2.0).round(),
            label.width,
            label.height,
        )?;
        if wait {
            tip.SetOpacity(0.0)?;
            let fade = c.CreateScalarKeyFrameAnimation()?;
            fade.SetDelayTime(duration_ms(TIP_AFTER_MS))?;
            fade.SetDuration(duration_ms(TIP_FADE_MS))?;
            fade.InsertKeyFrame(0.0, 0.0)?;
            fade.InsertKeyFrame(1.0, 1.0)?;
            tip.StartAnimation(h!("Opacity"), &fade)?;
        }
        self.surface.Children()?.InsertAtTop(&tip)?;
        self.tip = Some(tip);
        self.visual_height = (bar.1 + px(PANEL_GAP) + height + px(PANEL_SHADOW_MARGIN)) as i32;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The island is laid out between the measured bar items"
    )]
    fn draw_island(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        width: f32,
        bar_height: f32,
        left_end: f32,
        right_start: f32,
    ) -> Result<()> {
        let px = |logical: f32| (logical * look.scale).round();
        let style = look.widgets.island_style;
        let cover = if let Some(track) = &look.track {
            let cached =
                self.cover
                    .as_ref()
                    .is_some_and(|(source, _)| match (source, &track.artwork) {
                        (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                        (None, None) => true,
                        _ => false,
                    });
            if !cached {
                self.cover = media::artwork(track)
                    .map(|image| {
                        let surface = gfx.image_surface(image)?;
                        Ok::<_, anyhow::Error>((
                            track.artwork.clone(),
                            gfx.compositor.CreateSurfaceBrushWithSurface(&surface)?,
                        ))
                    })
                    .transpose()?;
            }
            self.cover.as_ref().map(|(_, brush)| brush.clone())
        } else {
            self.cover = None;
            None
        };
        let prepared_music = if style == IslandStyle::Bubble
            && let Some(track) = &look.track
        {
            Some(prepare_bubble_music(gfx, look, track)?)
        } else {
            None
        };
        let music = match style {
            IslandStyle::Notch => look.track.as_ref().map(|_| 0.0),
            IslandStyle::Bubble => prepared_music.as_ref().map(|music| music.width),
        };
        let triggers = timer::Beside::new(look, width, left_end).triggers(right_start, music);
        let [(_, music), (_, usage)] = triggers;
        let (Some(first), Some(last)) = (music.or(usage), usage.or(music)) else {
            return Ok(());
        };
        self.triggers_span = Span {
            left: first.left,
            right: last.right,
        };
        if music.is_some() {
            // Under the island, so it can slide behind it.
            self.draw_live_line(gfx, look, layers, bar_height, left_end)?;
        }
        let geometry = IslandGeometry::new(self.triggers_span, 0.0, look);
        let (compact, compact_height, divider_inset) = match style {
            IslandStyle::Notch => (
                island_surface(gfx, look, layers, geometry, bar_height)?,
                bar_height,
                px(7.0),
            ),
            IslandStyle::Bubble => {
                let (surface, pill_height) =
                    bubble_surface(gfx, look, layers, geometry, bar_height)?;
                (surface, pill_height, px(5.0))
            }
        };
        let divider = music
            .zip(usage)
            .map(|(music, usage)| ((music.right + usage.left) / 2.0).round());
        let c = &gfx.compositor;
        if let Some(x) = divider {
            add_visual(
                c,
                &compact,
                &c.CreateColorBrushWithColor(geometry.border())?.cast()?,
                x - self.triggers_span.left,
                divider_inset,
                px(1.0).max(1.0),
                (compact_height - 2.0 * divider_inset).max(1.0),
            )?;
        }
        let providers = island_providers(look);
        for (kind, span) in triggers {
            let Some(span) = span else {
                continue;
            };
            let geometry = IslandGeometry::new(span, 0.0, look);
            let segment = c.CreateContainerVisual()?;
            segment.SetSize(Vector2::new(geometry.width, compact_height))?;
            segment.SetOffset(Vector3::new(span.left - self.triggers_span.left, 0.0, 0.0))?;
            let content = segment.Children()?;
            compact.InsertAtTop(&segment)?;
            match kind {
                Island::Music => {
                    if let Some(track) = &look.track {
                        match style {
                            IslandStyle::Notch => draw_compact_player(
                                gfx,
                                &content,
                                geometry,
                                geometry.width,
                                compact_height,
                                track,
                                cover.as_ref(),
                            )?,
                            IslandStyle::Bubble => {
                                if let Some(prepared) = &prepared_music {
                                    draw_bubble_player(
                                        gfx,
                                        &content,
                                        geometry,
                                        compact_height,
                                        track,
                                        prepared,
                                        cover.as_ref(),
                                    )?;
                                }
                            }
                        }
                    }
                }
                Island::Volume => {}
                Island::Usage => {
                    let anchors = match style {
                        IslandStyle::Notch => {
                            draw_compact_usage(gfx, &content, geometry, compact_height, &providers)?
                        }
                        IslandStyle::Bubble => {
                            draw_bubble_usage(gfx, &content, geometry, compact_height, &providers)?
                        }
                    };
                    self.usage_anchors = anchors
                        .into_iter()
                        .map(|(provider, x)| (provider, look.screen.left + (span.left + x) as i32))
                        .collect();
                }
            }
            let (left, right) = match kind {
                Island::Music => (span.left, divider.unwrap_or(span.right)),
                Island::Usage => (divider.unwrap_or(span.left), span.right),
                Island::Volume => (span.left, span.right),
            };
            self.island_hits.push(IslandHit {
                bounds: (left, 0.0, right, bar_height),
                action: IslandAction::Toggle(kind),
            });
            if look.panel != Some(kind) {
                continue;
            }
            let desired = px(match kind {
                Island::Music => 360.0,
                Island::Usage | Island::Volume => ISLAND_EXPANDED_WIDTH,
            });
            let notch = NotchBody::new(self.triggers_span, bar_height, look.scale);
            self.panel_span = match style {
                // Grown from the notch: centred on all of it, and at least as
                // wide, so nothing in it peeks out beside the panel.
                IslandStyle::Notch if kind != Island::Volume => panel_span(
                    Span {
                        left: notch.left,
                        right: notch.left + notch.width,
                    },
                    width,
                    desired,
                ),
                IslandStyle::Notch => panel_span(span, width, desired),
                IslandStyle::Bubble => bubble_panel_span(self.triggers_span, width, desired),
            };
            let volume_span = if kind == Island::Music && look.status.volume.is_some() {
                let (music, volume) = volume_popover_layout(self.panel_span, width, look.scale);
                self.panel_span = music;
                Some(volume)
            } else {
                None
            };
            let geometry = IslandGeometry::new(self.panel_span, bar_height + px(PANEL_GAP), look);
            let height = px(look.panel_height());
            let theme = look.popup_theme();
            // With the notch style the notch itself grows into the panel, as
            // the iPhone's Dynamic Island does. The speaker's own slider and
            // the bubble style keep their glass panel.
            let morph = style == IslandStyle::Notch && kind != Island::Volume;
            let frosted = look.widgets.island_material == IslandMaterial::Frosted;
            let fill = notch_fill(look);
            // One group for the panel and its volume capsule, so they grow
            // together out of the part of the notch that was clicked.
            let group = c.CreateContainerVisual()?;
            group.SetSize(Vector2::new(width, geometry.top + height))?;
            layers.InsertAtTop(&group)?;
            let layers = &group.Children()?;
            let shape = morph
                .then(|| {
                    NotchShape::new(
                        gfx,
                        layers,
                        geometry,
                        height,
                        px(NOTCH_PANEL_RADIUS),
                        fill,
                        notch,
                        frosted.then_some(theme),
                    )
                })
                .transpose()?;
            if morph {
                // The panel's top covers the bar: a click there closes it,
                // rather than reaching a bar item hidden underneath.
                self.island_hits.push(IslandHit {
                    bounds: (
                        geometry.left,
                        0.0,
                        geometry.left + geometry.width,
                        bar_height,
                    ),
                    action: IslandAction::Toggle(kind),
                });
            }
            let content = match &shape {
                Some(shape) => shape.content.Children()?,
                None => popup_surface(gfx, theme, layers, geometry, height, px(PANEL_RADIUS))?,
            };
            let mut capsule = None;
            match kind {
                Island::Music => {
                    if let Some(track) = &look.track {
                        self.draw_player(gfx, &content, geometry, track, cover.as_ref())?;
                        if look.player_lyrics_shown() {
                            self.draw_lyrics(gfx, &content, geometry, &look.lyrics)?;
                        }
                    }
                    if let Some(rows) = &look.outputs {
                        self.draw_output_menu(gfx, layers, look, geometry, height, rows)?;
                    }
                    if let Some(span) = volume_span {
                        // Beside the player itself, not its lyrics.
                        let height = height.min(px(PLAYER_HEIGHT));
                        let volume_geometry = IslandGeometry::new(span, geometry.top, look);
                        let volume_content = if morph {
                            // A small bubble beside the island, of its stuff.
                            let bubble = c.CreateContainerVisual()?;
                            bubble.SetSize(Vector2::new(width, geometry.top + height))?;
                            layers.InsertAtTop(&bubble)?;
                            let children = if frosted {
                                popup_surface(
                                    gfx,
                                    theme,
                                    &bubble.Children()?,
                                    volume_geometry,
                                    height,
                                    span.width() / 2.0,
                                )?
                            } else {
                                solid_surface(
                                    c,
                                    &bubble.Children()?,
                                    volume_geometry,
                                    height,
                                    span.width() / 2.0,
                                    fill,
                                )?
                            };
                            capsule = Some((bubble, (span.left + span.right) / 2.0));
                            children
                        } else {
                            popup_surface(
                                gfx,
                                theme,
                                layers,
                                volume_geometry,
                                height,
                                span.width() / 2.0,
                            )?
                        };
                        self.draw_volume_capsule(gfx, &volume_content, volume_geometry, height)?;
                        // Keep the small bridge between surfaces interactive,
                        // so moving towards the volume does not dismiss it.
                        self.panel_span.left = self.panel_span.left.min(span.left);
                        self.panel_span.right = self.panel_span.right.max(span.right);
                    }
                }
                Island::Usage => {
                    self.draw_usage_panel(gfx, &content, geometry, height, look, &providers)?
                }
                Island::Volume => {}
            }
            let now = Instant::now();
            if std::mem::take(&mut self.panel_pop) {
                self.panel_popping = Some((kind, now));
            }
            let progress = |since: Instant, ms: u32| {
                now.duration_since(since).as_secs_f32() * 1000.0 / ms as f32
            };
            if let Some(shape) = shape {
                if let Some((since, motion)) = self.panel_closing {
                    // A rebuild while it closes carries the closing on.
                    let done = progress(since, motion.ms()).min(1.0);
                    shape.animate(c, notch, motion, done)?;
                    if let Some((bubble, _)) = &capsule {
                        fade_out(c, bubble, motion.ms(), done)?;
                    }
                } else if let Some((popping, since)) = self.panel_popping {
                    let done = progress(since, NOTCH_OPEN_MS);
                    if popping == kind && done < 1.0 {
                        shape.animate(c, notch, NotchMotion::Open, done)?;
                        if let Some((bubble, center)) = &capsule {
                            pop_panel(c, bubble, *center, 1.0, done)?;
                        }
                    } else {
                        self.panel_popping = None;
                    }
                }
                self.morph = Some(Morph {
                    shape,
                    notch,
                    capsule: capsule.map(|(bubble, _)| bubble),
                });
            } else if let Some((popping, since)) = self.panel_popping {
                let done = progress(since, PANEL_POP_MS);
                if popping == kind && done < 1.0 {
                    let from = (right - left) / self.panel_span.width().max(1.0);
                    pop_panel(c, &group, (left + right) / 2.0, from, done)?;
                } else {
                    self.panel_popping = None;
                }
            }
        }
        Ok(())
    }

    fn draw_usage_panel(
        &mut self,
        gfx: &Gfx,
        content: &VisualCollection,
        geometry: IslandGeometry,
        island_height: f32,
        look: &Look,
        providers: &[IslandProvider<'_>],
    ) -> Result<()> {
        let c = &gfx.compositor;
        let scale = geometry.scale;
        let px = |v| geometry.px(v);
        let island_width = geometry.width;
        let ink = geometry.ink();
        let title = strings::text();
        add_panel_text(
            gfx,
            content,
            title.usage_title,
            px(28.0),
            px(15.0),
            scale,
            13.0,
            true,
            ink,
            0.94,
        )?;
        let button_text = if look.usage_refreshing {
            title.usage_refreshing
        } else {
            title.usage_refresh
        };
        let button_label = gfx.text_brush_sized(button_text, scale, 11.5, true, ink)?;
        let button_width = button_label.width + px(20.0);
        let button_height = px(27.0);
        let button_left = island_width - px(23.0) - button_width;
        let button_top = px(8.0);
        add_rounded_box(
            c,
            content,
            button_left,
            button_top,
            button_width,
            button_height,
            px(13.5),
            geometry.control_fill(),
            Some(geometry.border()),
        )?;
        add_visual(
            c,
            content,
            &button_label.brush.cast()?,
            button_left + px(10.0),
            button_top + (button_height - button_label.height) / 2.0,
            button_label.width,
            button_label.height,
        )?;
        if !look.usage_refreshing {
            self.island_hits.push(geometry.hit(
                button_left,
                button_top,
                button_width,
                button_height,
                IslandAction::Refresh,
            ));
        }
        let body_top = px(42.0);
        let body_height = (island_height - body_top - px(26.0)).max(0.0);
        let content_height = px((look.panel_content_height() - 68.0).max(0.0));
        let maximum = ((content_height - body_height) / scale).max(0.0);
        self.usage_scroll = self.usage_scroll.clamp(0.0, maximum);
        let viewport = c.CreateContainerVisual()?;
        viewport.SetOffset(Vector3::new(0.0, body_top, 0.0))?;
        viewport.SetSize(Vector2::new(island_width, body_height))?;
        viewport.SetClip(&c.CreateInsetClip()?)?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2::new(island_width, content_height))?;
        body.SetOffset(Vector3::new(0.0, -px(self.usage_scroll), 0.0))?;
        viewport.Children()?.InsertAtTop(&body)?;
        content.InsertAtTop(&viewport)?;
        let rows = body.Children()?;
        let mut row_top = 6.0;
        for (provider, usage, accent) in providers {
            let y = px(row_top);
            row_top += usage_row_height(usage);
            let inset = px(23.0);
            add_visual(
                c,
                &rows,
                &c.CreateColorBrushWithColor(geometry.border())?.cast()?,
                inset,
                y - px(6.0),
                island_width - 2.0 * inset,
                1.0,
            )?;
            draw_usage_row(
                gfx,
                &rows,
                *provider,
                usage,
                *accent,
                scale,
                look.light,
                island_width,
                y,
            )?;
        }
        let bounds = (
            geometry.left,
            geometry.top + body_top,
            geometry.left + island_width,
            geometry.top + body_top + body_height,
        );
        if maximum > 0.0 {
            let [up, down] = [
                ('\u{E70E}', body_top + px(2.0), -1),
                ('\u{E70D}', body_top + body_height - px(22.0), 1),
            ]
            .map(|(symbol, top, direction)| -> Result<SpriteVisual> {
                let label = gfx.glyph_brush(&[(symbol, 1.0)], scale * 0.7, ink)?;
                let visual = add_visual(
                    c,
                    content,
                    &label.brush.cast()?,
                    island_width - px(22.0) + (px(18.0) - label.width) / 2.0,
                    top + (px(20.0) - label.height) / 2.0,
                    label.width,
                    label.height,
                )?;
                self.island_hits.push(geometry.hit(
                    island_width - px(22.0),
                    top,
                    px(18.0),
                    px(20.0),
                    IslandAction::ScrollUsage(direction),
                ));
                Ok(visual)
            });
            self.usage_viewport = Some(UsageViewport {
                content: body,
                maximum,
                scale,
                bounds,
                up: up?,
                down: down?,
            });
            self.position_usage_body()?;
        }
        let newest_age = providers
            .iter()
            .filter_map(|provider| provider.1.age_minutes())
            .min();
        if let Some(minutes) = newest_age {
            let status = format!("{} {minutes} min", title.usage_updated);
            let label = gfx.text_brush_sized(&status, scale, 11.0, false, ink)?;
            add_visual(
                c,
                content,
                &label.brush.cast()?,
                (island_width - label.width) / 2.0,
                island_height - px(21.0),
                label.width,
                label.height,
            )?
            .SetOpacity(0.53)?;
        }
        Ok(())
    }

    /// The output menu: a rounded frosted-glass list hanging under the
    /// player's output button, of the speakers and headphones to play to
    /// (a check on the one playing now) and Windows' Sound settings.
    fn draw_output_menu(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        look: &Look,
        player: IslandGeometry,
        player_height: f32,
        rows: &[(String, bool)],
    ) -> Result<()> {
        let px = |v| player.px(v);
        let c = &gfx.compositor;
        let width = px(OUTPUT_MENU_WIDTH).min(player.width);
        let height = px(output_menu_height(rows.len()));
        // Its right edge lines up with the output button's.
        let right = player.left + player.width - px(PLAYER_MARGIN) + px(4.0);
        let span = Span {
            left: (right - width).round(),
            right: right.round(),
        };
        let top = player.top + player_height + px(OUTPUT_MENU_GAP);
        let geometry = IslandGeometry::new(span, top, look);
        let menu = c.CreateContainerVisual()?;
        menu.SetSize(Vector2::new(player.left + player.width, top + height))?;
        // It grows from under the button, as iOS menus do.
        menu.SetCenterPoint(Vector3::new(span.right, top, 0.0))?;
        layers.InsertAtTop(&menu)?;
        let content = popup_surface(
            gfx,
            look.popup_theme(),
            &menu.Children()?,
            geometry,
            height,
            px(OUTPUT_MENU_RADIUS),
        )?;
        let ink = geometry.ink();
        let pad = px(OUTPUT_MENU_PADDING);
        let row_height = px(OUTPUT_MENU_ROW);
        let text_left = pad + px(30.0);
        let text_width = (width - text_left - pad - px(6.0)).max(px(20.0));
        let check = gfx.glyph_brush(&[('\u{E73E}', 0.8)], player.scale, ink)?;
        // The pointer's row lights with a soft wash (see `hover_output`).
        let (highlight, _) = retained_rounded_box(
            c,
            &content,
            pad,
            pad,
            width - 2.0 * pad,
            row_height,
            px(8.0),
            player_ink(geometry, 30),
            None,
        )?;
        highlight.SetOpacity(0.0)?;
        let mut hover_rows = Vec::new();
        let mut row = |y: f32, label: &str, checked: bool, action| -> Result<()> {
            hover_rows.push((
                geometry.left + pad,
                geometry.top + y,
                geometry.left + width - pad,
                geometry.top + y + row_height,
                y,
            ));
            let text = gfx.text_brush_fitted(label, player.scale, 13.0, false, ink, text_width)?;
            add_visual(
                c,
                &content,
                &text.brush.cast()?,
                text_left,
                (y + (row_height - text.height) / 2.0).round(),
                text.width,
                text.height,
            )?;
            if checked {
                add_visual(
                    c,
                    &content,
                    &check.brush.cast()?,
                    (pad + px(15.0) - check.width / 2.0).round(),
                    (y + (row_height - check.height) / 2.0).round(),
                    check.width,
                    check.height,
                )?;
            }
            self.island_hits
                .push(geometry.hit(pad, y, width - 2.0 * pad, row_height, action));
            Ok(())
        };
        let mut y = pad;
        for (index, (name, current)) in rows.iter().enumerate() {
            row(y, name, *current, IslandAction::ChooseOutput(index as u8))?;
            y += row_height;
        }
        if !rows.is_empty() {
            let line = px(1.0).max(1.0);
            add_visual(
                c,
                &content,
                &c.CreateColorBrushWithColor(geometry.border())?.cast()?,
                pad + px(10.0),
                (y + px(OUTPUT_MENU_SEPARATOR) / 2.0).round(),
                width - 2.0 * (pad + px(10.0)),
                line,
            )?;
            y += px(OUTPUT_MENU_SEPARATOR);
        }
        row(
            y,
            strings::text().sound_settings,
            false,
            IslandAction::ChooseOutput(u8::MAX),
        )?;
        self.output_hover = Some(OutputHover {
            highlight,
            rows: hover_rows,
            current: None,
        });
        // Just opened: it grows in from the button, quickly.
        if let Some(since) = self.output_menu_opened {
            let progress = motion_progress(since, Instant::now(), OUTPUT_MENU_OPEN_MS);
            if progress < 1.0 {
                let ease = c.CreateCubicBezierEasingFunction(
                    Vector2::new(0.2, 0.8),
                    Vector2::new(0.2, 1.0),
                )?;
                let grow = c.CreateVector3KeyFrameAnimation()?;
                grow.SetDuration(duration_ms(OUTPUT_MENU_OPEN_MS))?;
                grow.InsertKeyFrame(0.0, Vector3::new(0.9, 0.9, 1.0))?;
                grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(1.0, 1.0, 1.0), &ease)?;
                let fade = c.CreateScalarKeyFrameAnimation()?;
                fade.SetDuration(duration_ms(OUTPUT_MENU_OPEN_MS))?;
                fade.InsertKeyFrame(0.0, 0.0)?;
                fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
                start_at(&menu, h!("Scale"), &grow.cast()?, progress)?;
                start_at(&menu, h!("Opacity"), &fade.cast()?, progress)?;
            } else {
                self.output_menu_opened = None;
            }
        }
        Ok(())
    }

    /// The player, laid out as on the iPhone's lock screen and Dynamic
    /// Island: artwork and title, the timeline, then the controls.
    fn draw_player(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        track: &Track,
        cover: Option<&CompositionSurfaceBrush>,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let ink = geometry.ink();
        let solid = player_ink(geometry, 255);
        let (margin, top, art) = (px(PLAYER_MARGIN), px(PLAYER_TOP), px(PLAYER_ART));
        let now = Instant::now();

        // Everything in one layer, so switching apps can slide it.
        let player = c.CreateContainerVisual()?;
        player.SetSize(Vector2::new(geometry.width, px(PLAYER_HEIGHT)))?;
        layers.InsertAtTop(&player)?;
        // The page dots stay put beside the player while it slides.
        let pages = layers;
        let layers = &player.Children()?;
        self.player_motion
            .slide_in(c, &player, track.player, geometry.scale, now)?;
        self.player_motion.visual = Some(player.clone());

        // The artwork: a rounded square.
        let tile = c.CreateContainerVisual()?;
        tile.SetSize(Vector2::new(art, art))?;
        tile.SetOffset(Vector3::new(margin, top, 0.0))?;
        let corners = c.CreateRoundedRectangleGeometry()?;
        corners.SetSize(Vector2::new(art, art))?;
        corners.SetCornerRadius(Vector2::new(px(12.0), px(12.0)))?;
        tile.SetClip(&c.CreateGeometricClipWithGeometry(&corners)?)?;
        let tile_layers = tile.Children()?;
        match cover {
            Some(cover) => {
                add_visual(c, &tile_layers, &cover.cast()?, 0.0, 0.0, art, art)?;
            }
            None => {
                add_visual(
                    c,
                    &tile_layers,
                    &c.CreateColorBrushWithColor(geometry.control_fill())?
                        .cast()?,
                    0.0,
                    0.0,
                    art,
                    art,
                )?;
            }
        }
        layers.InsertAtTop(&tile)?;

        // Title and artist beside it, scrolling when they do not fit.
        let text_left = margin + art + px(14.0);
        let wave = px(22.0);
        let available = (geometry.width - text_left - margin - wave - px(12.0)).max(px(20.0));
        let title = gfx.text_brush_fitted(
            track_title(track),
            geometry.scale,
            15.0,
            true,
            ink,
            px(MARQUEE_MAX),
        )?;
        let artist = track.artist.trim();
        let artist = (!artist.is_empty())
            .then(|| {
                gfx.text_brush_fitted(artist, geometry.scale, 13.0, false, ink, px(MARQUEE_MAX))
            })
            .transpose()?;
        let line_gap = px(1.0);
        let block = title.height
            + artist
                .as_ref()
                .map_or(0.0, |artist| artist.height + line_gap);
        let title_y = (top + (art - block) / 2.0).round();
        marquee(
            c,
            layers,
            &title,
            text_left,
            title_y,
            available,
            1.0,
            geometry.scale,
        )?;
        let artist_y = title_y + title.height + line_gap;
        if let Some(artist) = &artist {
            marquee(
                c,
                layers,
                artist,
                text_left,
                artist_y,
                available,
                ARTIST_OPACITY,
                geometry.scale,
            )?;
        }
        if let Some(artist) = artist.as_ref().filter(|_| track.source.is_spotify()) {
            // The visible part of the name, underlined just under its baseline.
            let width = artist.width.min(available);
            let thickness = px(1.0).max(1.0);
            let baseline = gfx.text_baseline(geometry.scale, 13.0, false)?;
            let underline = add_visual(
                c,
                layers,
                &c.CreateColorBrushWithColor(player_ink(geometry, 255))?
                    .cast()?,
                text_left,
                (artist_y + baseline + px(1.5)).round(),
                width,
                thickness,
            )?;
            underline.SetOpacity(if self.artist_hover {
                ARTIST_OPACITY
            } else {
                0.0
            })?;
            let hit = geometry.hit(
                text_left,
                artist_y,
                width,
                artist.height,
                IslandAction::OpenArtist,
            );
            self.island_hits.push(hit);
            self.artist_link = Some(ArtistLink { underline, hit });
        }
        if track.source.is_known() {
            // The artwork and as much of the text as there is, in one piece.
            let text = artist
                .as_ref()
                .map_or(title.width, |artist| artist.width.max(title.width));
            self.island_hits.push(geometry.hit(
                margin,
                top,
                text_left + text.min(available) - margin,
                art,
                IslandAction::OpenPlaying,
            ));
        }
        // The same bars from draw to draw, so they ease between playing
        // and paused rather than jump.
        let waveform = self.player_motion.waveform(
            c,
            geometry.scale,
            wave,
            px(18.0),
            player_ink(geometry, 150),
        )?;
        waveform.place(
            layers,
            geometry.width - margin - wave,
            top + art / 2.0 - px(18.0) / 2.0,
        )?;
        waveform.set_playing(c, track.playing)?;
        // The wheel over the artwork and title switches between apps.
        self.player_switch_area = Some((
            geometry.left + margin,
            geometry.top + top,
            geometry.left + geometry.width - margin,
            geometry.top + top + art,
        ));

        self.draw_progress(gfx, layers, geometry, track)?;

        // The controls: large solid symbols, no buttons around them.
        let row = px(PLAYER_TOP + PLAYER_ART + PLAYER_CONTROLS);
        let center = geometry.width / 2.0;
        let pad = px(8.0);
        // Play and pause swapped since the last draw: the new symbol grows
        // in as the old one shrinks away, as on iOS.
        let swapped = self
            .player_motion
            .last
            .is_some_and(|(player, playing)| player == track.player && playing != track.playing);
        if swapped {
            self.player_motion.morph = Some(now);
        }
        self.player_motion.last = Some((track.player, track.playing));
        let morph = self
            .player_motion
            .morph
            .map(|since| motion_progress(since, now, PLAY_MORPH_MS))
            .filter(|progress| *progress < 1.0);
        self.player_motion.controls.clear();
        for (control, symbol, enabled, offset, size) in [
            (
                MediaControl::Previous,
                MediaSymbol::Previous,
                track.previous,
                -70.0,
                30.0,
            ),
            (
                MediaControl::PlayPause,
                if track.playing {
                    MediaSymbol::Pause
                } else {
                    MediaSymbol::Play
                },
                track.toggle,
                0.0,
                34.0,
            ),
            (
                MediaControl::Next,
                MediaSymbol::Next,
                track.next,
                70.0,
                30.0,
            ),
        ] {
            let size = px(size);
            let x = (center + px(offset) - size / 2.0).round();
            let y = (row - size / 2.0).round();
            // The soft circle that lights up behind a pressed control.
            let glow = size + px(18.0);
            let (highlight, _) = retained_rounded_box(
                c,
                layers,
                (x + size / 2.0 - glow / 2.0).round(),
                (y + size / 2.0 - glow / 2.0).round(),
                glow,
                glow,
                glow / 2.0,
                player_ink(geometry, 34),
                None,
            )?;
            highlight.SetOpacity(0.0)?;
            let symbol_visual = media_symbol_visual(gfx, symbol, size, solid, x, y)?;
            symbol_visual.SetOpacity(if enabled { 1.0 } else { 0.3 })?;
            layers.InsertAtTop(&symbol_visual)?;
            if let (MediaControl::PlayPause, Some(progress)) = (control, morph) {
                let previous = if track.playing {
                    MediaSymbol::Play
                } else {
                    MediaSymbol::Pause
                };
                let ghost = media_symbol_visual(gfx, previous, size, solid, x, y)?;
                layers.InsertAtTop(&ghost)?;
                swap_symbols(c, &ghost, &symbol_visual, progress)?;
            }
            if enabled {
                self.island_hits.push(geometry.hit(
                    x - pad,
                    y - pad,
                    size + 2.0 * pad,
                    size + 2.0 * pad,
                    IslandAction::Media(control),
                ));
            }
            self.player_motion
                .controls
                .push((control, symbol_visual, highlight));
        }
        // A press still under way when this was drawn carries on.
        if let Some((control, since)) = self.player_motion.bump {
            let progress = motion_progress(since, now, BUMP_MS);
            if progress < 1.0 {
                self.player_motion
                    .bump_control(c, control, progress, geometry.scale)?;
            } else {
                self.player_motion.bump = None;
            }
        }

        // Where the sound plays: AirPlay's place on the iPhone.
        let output = gfx.glyph_brush(&[(OUTPUT_GLYPH, 1.0)], geometry.scale, ink)?;
        let output_center = geometry.width - margin - px(12.0);
        add_visual(
            c,
            layers,
            &output.brush.cast()?,
            (output_center - output.width / 2.0).round(),
            (row - output.height / 2.0).round(),
            output.width,
            output.height,
        )?
        .SetOpacity(0.85)?;
        let target = px(32.0);
        self.island_hits.push(geometry.hit(
            output_center - target / 2.0,
            row - target / 2.0,
            target,
            target,
            IslandAction::Output,
        ));

        // With more than one app playing: a dot for each, to switch. They
        // stay still; the bright one slips across to the app now shown.
        if track.players.len() > 1 {
            let dot = px(6.0);
            let step = px(12.0);
            let dot_x = |index: usize| margin + px(4.0) + index as f32 * step;
            let dot_y = (row - dot / 2.0).round();
            let shown: Vec<_> = track.players.iter().take(6).collect();
            for (index, player) in shown.iter().enumerate() {
                let x = dot_x(index);
                add_rounded_box(
                    c,
                    pages,
                    x,
                    dot_y,
                    dot,
                    dot,
                    dot / 2.0,
                    player_ink(geometry, 80),
                    None,
                )?;
                self.island_hits.push(geometry.hit(
                    x - (step - dot) / 2.0,
                    row - px(12.0),
                    step,
                    px(24.0),
                    IslandAction::Player(player.id),
                ));
            }
            if let Some(index) = shown.iter().position(|player| player.id == track.player) {
                let (bright, _) = retained_rounded_box(
                    c,
                    pages,
                    dot_x(index),
                    dot_y,
                    dot,
                    dot,
                    dot / 2.0,
                    player_ink(geometry, 230),
                    None,
                )?;
                let motion = &mut self.player_motion;
                if let Some(previous) = motion.dot
                    && previous != index
                {
                    motion.dot_move = Some((dot_x(previous), now));
                }
                motion.dot = Some(index);
                if let Some((from, since)) = motion.dot_move {
                    let progress = motion_progress(since, now, DOT_SLIP_MS);
                    if progress < 1.0 {
                        let ease = c.CreateCubicBezierEasingFunction(
                            Vector2::new(0.3, 0.0),
                            Vector2::new(0.2, 1.0),
                        )?;
                        let slip = c.CreateScalarKeyFrameAnimation()?;
                        slip.SetDuration(duration_ms(DOT_SLIP_MS))?;
                        slip.InsertKeyFrame(0.0, from)?;
                        slip.InsertKeyFrameWithEasingFunction(1.0, dot_x(index), &ease)?;
                        start_at(&bright, h!("Offset.X"), &slip.cast()?, progress)?;
                    } else {
                        motion.dot_move = None;
                    }
                }
            }
        }
        Ok(())
    }

    fn draw_volume_capsule(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        pill_height: f32,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let ink = geometry.ink();
        if let Some(volume) = self.status.volume {
            self.volume_area = Some((
                geometry.left,
                geometry.top,
                geometry.left + geometry.width,
                geometry.top + pill_height,
            ));
            let symbol = if volume.muted {
                glyph::MUTE
            } else {
                glyph::VOLUME[volume.level.min(3) as usize]
            };
            let label = gfx.glyph_brush(&[(symbol, 1.0)], geometry.scale, ink)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                (geometry.width - label.width) / 2.0,
                // 25 px above the bottom of the player beside it.
                px(149.0) - label.height / 2.0,
                label.width,
                label.height,
            )?;
            self.island_hits.push(geometry.hit(
                (geometry.width - px(28.0)) / 2.0,
                px(135.0),
                px(28.0),
                px(28.0),
                IslandAction::Mute,
            ));
            let left = (geometry.width - px(4.0)) / 2.0;
            let top = px(34.0);
            let height = px(96.0);
            let percent = self.volume_target.unwrap_or(volume.percent);
            add_rounded_box(
                c,
                layers,
                left,
                top,
                px(4.0),
                height,
                px(2.0),
                geometry.control_fill(),
                None,
            )?;
            let (_, fill) = retained_rounded_box(
                c,
                layers,
                left,
                top,
                px(4.0),
                height,
                px(2.0),
                if geometry.light {
                    rgba(40, 48, 58, 220)
                } else {
                    rgba(240, 244, 250, 235)
                },
                None,
            )?;
            let label =
                gfx.text_brush_sized(&format!("{percent}%"), geometry.scale, 10.5, false, ink)?;
            let value = add_visual(
                c,
                layers,
                &label.brush.cast()?,
                (geometry.width - label.width) / 2.0,
                px(12.0),
                label.width,
                label.height,
            )?;
            value.SetOpacity(0.8)?;
            let mut controls = VolumeControls {
                fill,
                value,
                geometry,
                height,
                position_percent: None,
                label_percent: percent,
            };
            controls.move_to(percent)?;
            self.volume_controls = Some(controls);
            self.island_hits.push(geometry.hit(
                (geometry.width - px(28.0)) / 2.0,
                top - px(8.0),
                px(28.0),
                height + px(16.0),
                IslandAction::Volume(VolumeTrack {
                    center_x: geometry.left + geometry.width / 2.0,
                    top: geometry.top + top,
                    bottom: geometry.top + top + height,
                }),
            ));
        }
        Ok(())
    }

    /// The timeline: elapsed time, a thick rounded bar, and the time left.
    fn draw_progress(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        track: &Track,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let margin = px(PLAYER_MARGIN);
        let row = px(PLAYER_TOP + PLAYER_ART + PLAYER_TIMELINE);
        let Some(timeline) = track.timeline else {
            let text = if self.status.volume.is_some() {
                strings::text().media_no_progress
            } else {
                strings::text().media_no_output
            };
            let label = gfx.text_brush_fitted(
                text,
                geometry.scale,
                11.0,
                false,
                geometry.ink(),
                geometry.width - 2.0 * margin,
            )?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                margin,
                (row - label.height / 2.0).round(),
                label.width,
                label.height,
            )?
            .SetOpacity(0.55)?;
            return Ok(());
        };
        // Fixed places for the times, wide enough for the longest, so the
        // bar does not move as the digits change.
        let widest = gfx.text_brush_sized(
            &format!("\u{2212}{}", media_time(timeline.duration.as_secs())),
            geometry.scale,
            11.0,
            false,
            geometry.ink(),
        )?;
        let slot = widest.width.max(px(30.0));
        let gap = px(8.0);
        let left = margin + slot + gap;
        let width = (geometry.width - 2.0 * left).max(px(1.0));
        let thickness = px(PROGRESS_THICKNESS);
        let bar_top = (row - thickness / 2.0).round();
        if track.seekable() {
            self.island_hits.push(geometry.hit(
                left,
                row - px(10.0),
                width,
                px(20.0),
                IslandAction::Seek(Span {
                    left: geometry.left + left,
                    right: geometry.left + left + width,
                }),
            ));
        }
        add_rounded_box(
            c,
            layers,
            left,
            bar_top,
            width,
            thickness,
            thickness / 2.0,
            player_ink(geometry, 38),
            None,
        )?;
        let (_, fill) = retained_rounded_box(
            c,
            layers,
            left,
            bar_top,
            width,
            thickness,
            thickness / 2.0,
            player_ink(geometry, 150),
            None,
        )?;
        let label = gfx.text_brush_sized("0:00", geometry.scale, 11.0, false, geometry.ink())?;
        let elapsed = add_visual(
            c,
            layers,
            &label.brush.cast()?,
            margin,
            (row - label.height / 2.0).round(),
            label.width,
            label.height,
        )?;
        let total = add_visual(
            c,
            layers,
            &label.brush.cast()?,
            margin,
            (row - label.height / 2.0).round(),
            label.width,
            label.height,
        )?;
        elapsed.SetOpacity(0.55)?;
        total.SetOpacity(0.55)?;
        let mut controls = ProgressControls {
            fill,
            elapsed,
            total,
            geometry,
            width,
            elapsed_seconds: None,
            total_seconds: None,
            row,
            thickness,
            right_edge: geometry.width - margin,
        };
        controls.paint(gfx, timeline, Instant::now())?;
        self.progress_controls = Some(controls);
        Ok(())
    }

    /// The lyrics under the controls, lines scrolling by as they are sung,
    /// and the two small buttons that shift them.
    fn draw_lyrics(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        state: &lyrics::State,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let ink = geometry.ink();
        let margin = px(PLAYER_MARGIN);
        let width = geometry.width - 2.0 * margin;
        let top = px(PLAYER_HEIGHT);
        let view_height = px(LYRICS_VIEW);
        let sheet = match state {
            lyrics::State::Off | lyrics::State::Missing => return Ok(()),
            lyrics::State::Searching => {
                let label = gfx.text_brush_fitted(
                    strings::text().lyrics_searching,
                    geometry.scale,
                    13.0,
                    false,
                    ink,
                    width,
                )?;
                add_visual(
                    c,
                    layers,
                    &label.brush.cast()?,
                    ((geometry.width - label.width) / 2.0).round(),
                    (top + (view_height - label.height) / 2.0).round(),
                    label.width,
                    label.height,
                )?
                .SetOpacity(0.45)?;
                return Ok(());
            }
            lyrics::State::Found(sheet) => sheet,
        };
        // Pausing and the like draw the player again: the lines stay.
        let reused = self.lyrics_labels.as_ref().is_some_and(|labels| {
            Arc::ptr_eq(&labels.sheet, sheet)
                && labels.width == width
                && labels.scale == geometry.scale
                && labels.light == geometry.light
        });
        if !reused {
            let labels = sheet
                .lines
                .iter()
                .map(|line| {
                    let text = if line.text.is_empty() {
                        "\u{266A}"
                    } else {
                        &line.text
                    };
                    gfx.text_brush_wrapped(text, geometry.scale, LYRICS_FONT, true, ink, width)
                })
                .collect::<Result<Vec<_>>>()?;
            self.lyrics_labels = Some(LyricsLabels {
                sheet: sheet.clone(),
                width,
                scale: geometry.scale,
                light: geometry.light,
                labels,
            });
        }
        let Some(labels) = &self.lyrics_labels else {
            return Ok(());
        };
        let window = c.CreateContainerVisual()?;
        window.SetSize(Vector2::new(width, view_height))?;
        window.SetOffset(Vector3::new(margin, top, 0.0))?;
        window.SetClip(&c.CreateInsetClip()?)?;
        let strip = c.CreateContainerVisual()?;
        let rows = strip.Children()?;
        let mut y = 0.0;
        let mut lines = Vec::with_capacity(labels.labels.len());
        for label in &labels.labels {
            let line = add_visual(
                c,
                &rows,
                &label.brush.cast()?,
                0.0,
                y,
                label.width,
                label.height,
            )?;
            line.SetOpacity(LYRICS_DIM)?;
            lines.push((line, y, label.height));
            y = (y + label.height + px(LYRICS_GAP)).round();
        }
        let content = (y - px(LYRICS_GAP)).max(0.0);
        strip.SetSize(Vector2::new(width, content))?;
        window.Children()?.InsertAtTop(&strip)?;
        layers.InsertAtTop(&window)?;

        let row = top + view_height + px(21.0);
        for (text, by, right) in [
            (strings::text().lyrics_earlier, -LYRICS_NUDGE_MS, false),
            (strings::text().lyrics_later, LYRICS_NUDGE_MS, true),
        ] {
            let label =
                gfx.text_brush_fitted(text, geometry.scale, 11.5, true, ink, width / 3.0)?;
            let (box_width, box_height) = (label.width + px(20.0), px(24.0));
            let x = if right {
                geometry.width - margin - box_width
            } else {
                margin
            };
            let y = (row - box_height / 2.0).round();
            add_rounded_box(
                c,
                layers,
                x,
                y,
                box_width,
                box_height,
                box_height / 2.0,
                player_ink(geometry, 28),
                None,
            )?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                (x + px(10.0)).round(),
                (y + (box_height - label.height) / 2.0).round(),
                label.width,
                label.height,
            )?
            .SetOpacity(0.85)?;
            self.island_hits.push(geometry.hit(
                x,
                y,
                box_width,
                box_height,
                IslandAction::NudgeLyrics(by),
            ));
        }
        let shift = c.CreateSpriteVisual()?;
        shift.SetOpacity(0.5)?;
        layers.InsertAtTop(&shift)?;
        let view = LyricsView {
            sheet: sheet.clone(),
            strip,
            lines,
            content,
            height: view_height,
            current: None,
            shift,
            geometry,
            row,
        };
        view.paint_shift(gfx)?;
        self.lyrics_view = Some(view);
        Ok(())
    }

    /// The line being sung, in a pill of the bar beside the island.
    fn draw_live_line(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        bar_height: f32,
        left_end: f32,
    ) -> Result<()> {
        let lyrics::State::Found(sheet) = &look.lyrics else {
            return Ok(());
        };
        let px = |logical: f32| (logical * look.scale).round();
        let inset = px(BUBBLE_VERTICAL_INSET);
        // As close to the island as to the bar's edges: on a notch, in under
        // its flared shoulder.
        let shoulder = (12.0 * look.scale).min(bar_height / 2.0);
        let right = match look.widgets.island_style {
            IslandStyle::Notch => (self.triggers_span.left + shoulder - inset).round(),
            IslandStyle::Bubble => self.triggers_span.left - px(LIVE_GAP),
        };
        let width = px(LIVE_WIDTH).min(right - left_end - 2.0 * px(LIVE_GAP));
        if !look.widgets.live_lyrics || width < px(LIVE_MIN_WIDTH) {
            return Ok(());
        }
        let span = Span {
            left: right - width,
            right,
        };
        let c = &gfx.compositor;
        let geometry = IslandGeometry::new(span, 0.0, look);
        let height = bar_height - 2.0 * inset;
        // Nothing of it reaches past the middle of the island.
        let stage = c.CreateContainerVisual()?;
        stage.SetSize(Vector2::new(
            ((self.triggers_span.left + self.triggers_span.right) / 2.0).round(),
            bar_height,
        ))?;
        stage.SetClip(&c.CreateInsetClip()?)?;
        layers.InsertAtTop(&stage)?;
        let pill = c.CreateContainerVisual()?;
        pill.SetSize(Vector2::new(width, bar_height))?;
        stage.Children()?.InsertAtTop(&pill)?;
        let layers = &pill.Children()?;
        match look.widgets.island_style {
            IslandStyle::Notch => {
                let brush = c.CreateMaskBrush()?;
                brush.SetSource(&c.CreateColorBrushWithColor(geometry.control_fill())?)?;
                brush.SetMask(&gfx.snug_pill_mask(
                    width,
                    height,
                    shoulder,
                    inset,
                    px(LIVE_CORNER),
                )?)?;
                add_visual(c, layers, &brush.cast()?, 0.0, inset, width, height)?;
            }
            IslandStyle::Bubble => add_rounded_box(
                c,
                layers,
                0.0,
                inset,
                width,
                height,
                height / 2.0,
                geometry.control_fill(),
                None,
            )?,
        }
        let window = c.CreateContainerVisual()?;
        window.SetSize(Vector2::new(width - 2.0 * px(LIVE_PADDING), height))?;
        window.SetOffset(Vector3::new(px(LIVE_PADDING), inset, 0.0))?;
        let clip = c.CreateInsetClip()?;
        window.SetClip(&clip)?;
        layers.InsertAtTop(&window)?;

        // Shown while the pointer is over the line.
        let ink = player_ink(geometry, 235);
        let button_width = px(LIVE_BUTTON);
        let button = c.CreateContainerVisual()?;
        button.SetSize(Vector2::new(button_width, bar_height))?;
        button.SetOffset(Vector3::new(width - button_width, 0.0, 0.0))?;
        layers.InsertAtTop(&button)?;
        let icon = px(13.0);
        button.Children()?.InsertAtTop(&media_symbol_visual(
            gfx,
            MediaSymbol::SlideAway,
            icon,
            ink,
            ((button_width - icon) / 2.0).round(),
            ((bar_height - icon) / 2.0).round(),
        )?)?;

        // The microphone, behind the island until the line is and the
        // pointer is on it: the island grown a little to the left, of the
        // same stuff and outline, its other end out of sight behind it.
        let notch = NotchBody::new(self.triggers_span, bar_height, look.scale);
        let tab = px(LIVE_MIC);
        let (tab_left, tab_top, tab_height, lip, edge) = match look.widgets.island_style {
            IslandStyle::Notch => {
                let lip = (12.0 * look.scale).min(bar_height / 2.0);
                (notch.left - tab - lip, 0.0, bar_height, lip, notch.left)
            }
            IslandStyle::Bubble => {
                let edge = self.triggers_span.left;
                (edge - tab, inset, height, 0.0, edge)
            }
        };
        let tab_left = tab_left.round();
        let tab_width = (lip + tab + px(LIVE_MIC_OVERLAP)).round();
        let mic = c.CreateContainerVisual()?;
        mic.SetSize(Vector2::new(tab_width, bar_height))?;
        stage.Children()?.InsertAtTop(&mic)?;
        match look.widgets.island_style {
            IslandStyle::Notch => {
                let brush = c.CreateMaskBrush()?;
                brush.SetSource(&c.CreateColorBrushWithColor(notch_fill(look))?)?;
                brush.SetMask(&gfx.island_mask(tab_width, tab_height, look.scale)?)?;
                add_visual(
                    c,
                    &mic.Children()?,
                    &brush.cast()?,
                    0.0,
                    tab_top,
                    tab_width,
                    tab_height,
                )?;
            }
            IslandStyle::Bubble => add_rounded_box(
                c,
                &mic.Children()?,
                0.0,
                tab_top,
                tab_width,
                tab_height,
                tab_height / 2.0,
                bubble_fill(look),
                None,
            )?,
        }
        let icon = px(16.0);
        mic.Children()?.InsertAtTop(&media_symbol_visual(
            gfx,
            MediaSymbol::Microphone,
            icon,
            ink,
            // A touch towards the island: the outer corner is round.
            (lip + (tab - icon) / 2.0 + px(3.0)).round(),
            ((bar_height - icon) / 2.0).round(),
        )?)?;
        let mic_hit = IslandHit {
            bounds: (tab_left + lip / 2.0, 0.0, edge + px(4.0), bar_height),
            action: IslandAction::TuckLyrics(false),
        };

        if look.lyrics_tucked {
            // An open panel covers its place.
            self.live_hover &= look.panel.is_none();
            if self.live_hover {
                self.island_hits.push(mic_hit);
            }
        } else {
            self.island_hits.push(IslandHit {
                bounds: (span.right - button_width, 0.0, span.right, bar_height),
                action: IslandAction::TuckLyrics(true),
            });
            self.island_hits.push(IslandHit {
                bounds: (span.left, 0.0, span.right, bar_height),
                action: IslandAction::Toggle(Island::Music),
            });
            self.live_span = span;
        }
        let mic_hidden = (edge + px(8.0)).round();
        let hidden_at = self.triggers_span.left + px(26.0);
        let progress = self.live_tuck.map_or(1.0, |since| {
            motion_progress(since, Instant::now(), LIVE_TUCK_MS)
        });
        if progress >= 1.0 {
            self.live_tuck = None;
        }
        place_live_line(c, &pill, span.left, hidden_at, look.lyrics_tucked, progress)?;
        let mic_out = look.lyrics_tucked && self.live_hover;
        mic.SetOffset(Vector3::new(
            if mic_out { tab_left } else { mic_hidden },
            0.0,
            0.0,
        ))?;
        mic.SetOpacity(if mic_out { 1.0 } else { 0.0 })?;
        if !look.lyrics_tucked && progress < 1.0 {
            // Clicked: it goes back in as the line comes out.
            slide_mic(c, &mic, Some(tab_left), mic_hidden, false)?;
        }
        let button_shown = self.live_hover && !look.lyrics_tucked;
        button.SetOpacity(if button_shown { 1.0 } else { 0.0 })?;
        // Keeps the words clear of the button while it shows.
        let covered = button_width - px(LIVE_PADDING);
        clip.SetRightInset(if button_shown { covered } else { 0.0 })?;
        self.live_line = Some(LiveLine {
            stage,
            sheet: sheet.clone(),
            window,
            width: width - 2.0 * px(LIVE_PADDING),
            height,
            geometry,
            button,
            clip,
            covered,
            mic,
            mic_hit,
            mic_home: tab_left,
            mic_hidden,
            current: None,
            text: None,
        });
        Ok(())
    }

    /// Lights up the line sung now and waits for the next. Nothing runs in
    /// between: the clock is the player's, kept in `Timeline`.
    pub fn lyrics_tick(&mut self, gfx: &Gfx) -> Result<()> {
        let shown = self.music_popup_shown();
        let timeline = match &self.seek_gesture {
            Some(gesture) => gesture
                .track
                .timeline
                .map(|timeline| timeline.preview(gesture.fraction)),
            None => self
                .look
                .as_ref()
                .and_then(|look| look.track.as_ref())
                .and_then(|track| track.timeline),
        };
        let mut wait = None;
        let sheet = self
            .lyrics_view
            .as_ref()
            .filter(|_| shown)
            .map(|view| view.sheet.clone())
            .or_else(|| self.live_line.as_ref().map(|live| live.sheet.clone()));
        if let Some(sheet) = sheet
            && let Some(timeline) = timeline
        {
            let now = Instant::now();
            let position = timeline.position_at(now).as_millis() as i64 + LYRICS_LEAD_MS;
            let (line, next) = sheet.at(position);
            let advancing = timeline.advancing(now);
            if let Some(view) = &mut self.lyrics_view
                && shown
            {
                view.show(&gfx.compositor, line)?;
            }
            if let Some(live) = &mut self.live_line {
                live.show(gfx, line, next.filter(|_| advancing))?;
            }
            if advancing {
                wait = next;
            }
        }
        // SAFETY: A timer on our own window, for one line at a time.
        unsafe {
            if let Some(wait) = wait {
                let wait = (wait + 1).clamp(10, 60_000) as u32;
                self.lyrics_timer = SetTimer(Some(self.hwnd), LYRICS_TIMER, wait, None) != 0;
            } else if std::mem::take(&mut self.lyrics_timer) {
                let _ = KillTimer(Some(self.hwnd), LYRICS_TIMER);
            }
        }
        Ok(())
    }

    fn sync_progress_watch(&mut self) {
        let shown = self.music_popup_shown() || self.mirrors.iter().any(MenuBar::music_popup_shown);
        let follows = shown
            || self.live_line.is_some()
            || self.mirrors.iter().any(|bar| bar.live_line.is_some());
        // A copy with the reader on loan cannot tell what the other bars
        // show: it only ever starts it, and the primary bar stops it.
        if let Some(media) = &self.media
            && (follows || self.mirror.is_none())
        {
            media.show_progress(follows);
        }
        let ticking = shown
            && self.progress_controls.is_some()
            && (self
                .seek_gesture
                .as_ref()
                .is_some_and(|gesture| gesture.pending.is_some())
                || self
                    .look
                    .as_ref()
                    .and_then(|look| look.track.as_ref())
                    .and_then(|track| track.timeline)
                    .is_some_and(|timeline| timeline.advancing(Instant::now())));
        if ticking != self.progress_timer {
            // This timer only advances cached position/time labels while the
            // player popup is visible. No API calls, artwork reads or polling.
            unsafe {
                self.progress_timer = if ticking {
                    SetTimer(Some(self.hwnd), PROGRESS_TIMER, 1000, None) != 0
                } else {
                    let _ = KillTimer(Some(self.hwnd), PROGRESS_TIMER);
                    false
                };
            }
        }
    }

    /// Whether this bar shows the music popup now.
    fn music_popup_shown(&self) -> bool {
        self.panel == Some(Island::Music) && self.visible && (!self.auto_hide || self.revealed)
    }

    pub fn progress_tick(&mut self, gfx: &Gfx) -> Result<()> {
        let stale = self.seek_gesture.as_ref().is_some_and(|gesture| {
            self.look
                .as_ref()
                .and_then(|look| look.track.as_ref())
                .is_none_or(|track| !track.same_seek_target(&gesture.track))
                || gesture.pending.is_some_and(|(serial, until)| {
                    Instant::now() >= until
                        || self.media.as_ref().is_none_or(|watch| {
                            gesture.settled(
                                self.look.as_ref().and_then(|look| look.track.as_ref()),
                                watch.seek_result(serial),
                                Instant::now(),
                            )
                        })
                })
        });
        if stale {
            self.cancel_progress();
        }
        if let Some(timeline) = self
            .look
            .as_ref()
            .and_then(|look| look.track.as_ref())
            .and_then(|track| track.timeline)
            && let Some(controls) = &mut self.progress_controls
        {
            let preview = self
                .seek_gesture
                .as_ref()
                .and_then(|gesture| {
                    gesture
                        .track
                        .timeline
                        .map(|timeline| timeline.preview(gesture.fraction))
                })
                .unwrap_or(timeline);
            controls.paint(gfx, preview, Instant::now())?;
        }
        self.sync_progress_watch();
        self.lyrics_tick(gfx)
    }

    fn seeking(&self) -> bool {
        self.seek_gesture
            .as_ref()
            .is_some_and(|gesture| gesture.pending.is_none())
    }
    pub fn press_progress(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<bool> {
        self.suppress_seek_release = false;
        let Some(span) = self.island_hits.iter().find_map(|hit| match hit.action {
            IslandAction::Seek(span) if hit.at(x, y) => Some(span),
            _ => None,
        }) else {
            return Ok(false);
        };
        let Some(track) = self
            .look
            .as_ref()
            .and_then(|look| look.track.as_ref())
            .filter(|track| track.seekable())
            .cloned()
        else {
            return Ok(false);
        };
        let Some(fraction) = span.fraction(x) else {
            return Ok(false);
        };
        self.release_volume(None)?;
        self.seek_gesture = Some(SeekGesture {
            span,
            track,
            fraction,
            pending: None,
        });
        unsafe {
            SetCapture(self.hwnd);
        }
        self.progress_tick(gfx)?;
        Ok(true)
    }
    fn move_progress(&mut self, x: f32) {
        if let Some(gesture) = &mut self.seek_gesture
            && gesture.pending.is_none()
            && let Some(fraction) = gesture.span.fraction(x)
        {
            gesture.fraction = fraction;
        }
    }
    pub fn release_progress(&mut self, x: Option<f32>) -> bool {
        if !self.seeking() {
            return x.is_some() && std::mem::take(&mut self.suppress_seek_release);
        }
        if let Some(x) = x {
            self.move_progress(x);
        }
        let gesture = self.seek_gesture.take();
        self.suppress_seek_release = true;
        // Clear the gesture before ReleaseCapture can notify its owner.
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        if x.is_some_and(f32::is_finite)
            && let Some(mut gesture) = gesture
            && self
                .look
                .as_ref()
                .and_then(|look| look.track.as_ref())
                .is_some_and(|track| track.same_seek_target(&gesture.track))
            && let Some(serial) = self
                .media
                .as_ref()
                .and_then(|watch| watch.seek(&gesture.track, gesture.fraction))
        {
            gesture.pending = Some((serial, Instant::now() + Duration::from_secs(5)));
            self.seek_gesture = Some(gesture);
        }
        true
    }
    fn cancel_progress(&mut self) {
        self.release_progress(None);
        self.seek_gesture = None;
    }

    pub fn press_volume(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        self.suppress_volume_release = false;
        let Some(hit) = self
            .island_hits
            .iter()
            .find(|hit| hit.at(x, y) && matches!(hit.action, IslandAction::Volume(_)))
        else {
            return Ok(());
        };
        let IslandAction::Volume(span) = hit.action else {
            return Ok(());
        };
        self.volume_drag = Some(span);
        // SAFETY: Capture only for a live slider drag, never to activate the bar.
        unsafe {
            SetCapture(self.hwnd);
        }
        self.queue_volume(span, y);
        self.paint_volume_preview(gfx)
    }

    /// The wheel over the open timer changes its minutes. Over the island:
    /// over the volume slider it changes the
    /// volume (in `fine` steps with Shift); over the player's artwork and
    /// title it switches to the next or previous app playing; elsewhere it
    /// scrolls the AI usage list.
    pub fn scroll_island_at(
        &mut self,
        gfx: &Gfx,
        point: POINT,
        delta: i16,
        fine: bool,
    ) -> Result<bool> {
        let on_bar = (
            (point.x - self.bounds.left) as f32,
            (point.y - self.bounds.top) as f32,
        );
        if self.scroll_timer(gfx, on_bar, delta)? {
            return Ok(true);
        }
        if delta != 0
            && let Some((left, top, right, bottom)) = self.volume_area
            && matches!(self.panel, Some(Island::Music | Island::Volume))
        {
            let (x, y) = (
                (point.x - self.bounds.left) as f32,
                (point.y - self.bounds.top) as f32,
            );
            if x >= left && x < right && y >= top && y < bottom {
                self.scroll_volume(gfx, delta, fine)?;
                return Ok(true);
            }
        }
        if delta != 0
            && self.music_popup_shown()
            && let Some((left, top, right, bottom)) = self.player_switch_area
        {
            let (x, y) = (
                (point.x - self.bounds.left) as f32,
                (point.y - self.bounds.top) as f32,
            );
            if x >= left && x < right && y >= top && y < bottom {
                // Wheel up goes back, as on a list.
                // One switch per flick: a wheel sends many steps at once.
                if self
                    .player_motion
                    .slide
                    .as_ref()
                    .is_some_and(|slide| slide.since.elapsed() < Duration::from_millis(350))
                {
                    return Ok(true);
                }
                let direction = if delta > 0 { -1 } else { 1 };
                let track = self.look.as_ref().and_then(|look| look.track.as_ref());
                if let Some((id, from)) =
                    track.and_then(|track| Some((track.adjacent_player(direction)?, track.player)))
                {
                    self.player_motion.start_slide(f32::from(direction), from)?;
                    self.cancel_progress();
                    if let Some(media) = &self.media {
                        media.select(id);
                    }
                }
                return Ok(true);
            }
        }
        self.scroll_usage_at(point, delta)
    }

    /// Turns the volume up or down by the wheel, through the same few
    /// writes a second as dragging the slider.
    fn scroll_volume(&mut self, gfx: &Gfx, delta: i16, fine: bool) -> Result<()> {
        if self.volume_drag.is_some() {
            return Ok(()); // The button held decides.
        }
        let step = if fine { VOLUME_FINE_STEP } else { VOLUME_STEP };
        let change = wheel_percent(&mut self.volume_wheel, delta, step);
        if change == 0 {
            return Ok(());
        }
        if self.pending_volume.is_none()
            && let Some(now) = self.audio.as_mut().and_then(AudioWatch::volume)
        {
            // From where it is: a copy of the bar does not hear every change.
            self.status.volume = Some(now);
        }
        let Some(volume) = self.status.volume else {
            return Ok(());
        };
        let from = self.pending_volume.unwrap_or(volume.percent);
        let percent = (i32::from(from) + change).clamp(0, 100) as u8;
        if percent == from && !volume.muted {
            return Ok(()); // Already at the end.
        }
        self.queue_percent(percent);
        self.paint_volume_preview(gfx)
    }

    pub fn scroll_usage_at(&mut self, point: POINT, delta: i16) -> Result<bool> {
        if !self.visible || (self.auto_hide && !self.revealed) || delta == 0 {
            return Ok(false);
        }
        let Some(viewport) = &self.usage_viewport else {
            return Ok(false);
        };
        let (x, y) = (
            (point.x - self.bounds.left) as f32,
            (point.y - self.bounds.top) as f32,
        );
        let (left, top, right, bottom) = viewport.bounds;
        if x < left || x >= right || y < top || y >= bottom {
            return Ok(false);
        }
        self.scroll_usage(-f32::from(delta) / 120.0 * 48.0)
    }

    fn scroll_usage(&mut self, delta: f32) -> Result<bool> {
        let Some(viewport) = &self.usage_viewport else {
            return Ok(false);
        };
        let next = (self.usage_scroll + delta).clamp(0.0, viewport.maximum);
        if next != self.usage_scroll {
            self.usage_scroll = next;
            self.position_usage_body()?;
        }
        Ok(true)
    }

    fn position_usage_body(&mut self) -> Result<()> {
        let Some(viewport) = &self.usage_viewport else {
            return Ok(());
        };
        let offset = (self.usage_scroll * viewport.scale).round();
        viewport
            .content
            .SetOffset(Vector3::new(0.0, -offset, 0.0))?;
        viewport
            .up
            .SetOpacity(if self.usage_scroll > 0.0 { 0.8 } else { 0.22 })?;
        viewport
            .down
            .SetOpacity(if self.usage_scroll < viewport.maximum {
                0.8
            } else {
                0.22
            })?;
        Ok(())
    }

    fn paint_volume_preview(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(percent) = self.volume_target
            && let Some(controls) = &mut self.volume_controls
        {
            controls.paint(gfx, percent)?;
        }
        Ok(())
    }

    fn queue_volume(&mut self, span: VolumeTrack, y: f32) {
        self.queue_percent(volume_percent(span, y));
    }

    fn queue_percent(&mut self, percent: u8) {
        self.volume_target = Some(percent);
        if let Some(controls) = &mut self.volume_controls {
            // Optimistic GPU-only feedback is independent of endpoint latency.
            // Audio writes still proceed if device loss interrupts this paint;
            // the existing graphics heartbeat owns recovery.
            let _ = controls.move_to(percent);
        }
        if self.pending_volume == Some(percent)
            || (self.pending_volume.is_none()
                && self
                    .status
                    .volume
                    .is_some_and(|v| v.percent == percent && !v.muted))
        {
            return;
        }
        let arm = self.pending_volume.is_none();
        self.pending_volume = Some(percent);
        if arm {
            // At most 30 endpoint writes/second during dragging; no idle timer.
            unsafe {
                SetTimer(Some(self.hwnd), VOLUME_TIMER, 33, None);
            }
        }
    }

    pub fn flush_volume(&mut self) -> Result<()> {
        // SAFETY: Our own short-lived drag timer.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), VOLUME_TIMER);
        }
        if self.volume_drag.is_none() {
            // The wheel's: written now, the endpoint has it from here on.
            self.volume_target = None;
        }
        if let Some(percent) = self.pending_volume.take()
            && let Some(audio) = &mut self.audio
        {
            audio.set_percent(percent)?;
        }
        Ok(())
    }

    pub fn release_volume(&mut self, y: Option<f32>) -> Result<bool> {
        let Some(span) = self.volume_drag.take() else {
            return Ok(y.is_some() && std::mem::take(&mut self.suppress_volume_release));
        };
        self.suppress_volume_release = true;
        if let Some(y) = y {
            self.queue_volume(span, y);
        }
        // Clear state first: ReleaseCapture posts a capture-lost notification.
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        if let Err(error) = self.flush_volume() {
            muelle_shell::log::line(&format!("ajustar volumen: {error:#}"));
        }
        self.volume_target = None;
        Ok(true)
    }
}

fn primary_button_pressed() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    unsafe {
        let primary = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
            0x01
        } else {
            0x02
        };
        windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(primary) < 0
    }
}

/// Whole percent to change the volume by for a turn of the wheel, `step` for
/// each notch (120). Touchpads and fine wheels turn in fractions of one:
/// `rest` keeps what does not make a percent yet, until the wheel turns back.
fn wheel_percent(rest: &mut i32, delta: i16, step: i32) -> i32 {
    let turned = i32::from(delta) * step;
    if rest.signum() == -turned.signum() {
        *rest = 0;
    }
    let total = *rest + turned;
    *rest = total % 120;
    total / 120
}

fn volume_percent(span: VolumeTrack, y: f32) -> u8 {
    let height = span.bottom - span.top;
    if height <= 0.0 || !y.is_finite() {
        return 0;
    }
    (((span.bottom - y) / height).clamp(0.0, 1.0) * 100.0).round() as u8
}

/// The volume capsule centred under the speaker icon at `center`, kept on
/// screen.
fn volume_span_under(center: f32, width: f32, scale: f32) -> Span {
    let px = |value: f32| (value * scale).round();
    let capsule = px(44.0);
    let margin = px(8.0);
    let left = (center - capsule / 2.0)
        .round()
        .clamp(margin, (width - margin - capsule).max(margin));
    Span {
        left,
        right: left + capsule,
    }
}

/// Prefer the player's right edge, then its left. On narrow displays reserve
/// space for the capsule instead of covering the progress or playback buttons.
fn volume_popover_layout(panel: Span, width: f32, scale: f32) -> (Span, Span) {
    let px = |value: f32| (value * scale).round();
    let margin = px(12.0).min(width / 10.0);
    let available = (width - margin * 2.0).max(0.0);
    let capsule = px(44.0).min(available / 3.0);
    let gap = px(8.0).min(available / 10.0);
    let player_width = panel.width().min((available - capsule - gap).max(0.0));
    let mut left = panel
        .left
        .clamp(margin, (width - margin - player_width).max(margin));
    let volume_left = if left + player_width + gap + capsule <= width - margin {
        left + player_width + gap
    } else if left - gap - capsule >= margin {
        left - gap - capsule
    } else {
        left = (width - margin - player_width - gap - capsule).max(margin);
        left + player_width + gap
    };
    (
        Span {
            left,
            right: left + player_width,
        },
        Span {
            left: volume_left,
            right: volume_left + capsule,
        },
    )
}

fn media_time(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn same_volume_indicator(old: Option<Volume>, new: Option<Volume>) -> bool {
    old.map(|v| (v.level, v.muted)) == new.map(|v| (v.level, v.muted))
}

#[derive(Clone, Copy)]
struct IslandGeometry {
    left: f32,
    top: f32,
    width: f32,
    scale: f32,
    light: bool,
}

impl IslandGeometry {
    fn new(span: Span, top: f32, look: &Look) -> Self {
        Self {
            left: span.left,
            top,
            width: span.width(),
            scale: look.scale,
            light: look.light,
        }
    }

    fn hit(self, x: f32, y: f32, width: f32, height: f32, action: IslandAction) -> IslandHit {
        let left = self.left + x;
        let top = self.top + y;
        IslandHit {
            bounds: (left, top, left + width, top + height),
            action,
        }
    }

    fn px(self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }
    fn ink(self) -> Ink {
        if self.light { Ink::Dark } else { Ink::Light }
    }
    fn control_fill(self) -> Color {
        if self.light {
            rgba(0, 0, 0, 18)
        } else {
            rgba(255, 255, 255, 27)
        }
    }
    fn border(self) -> Color {
        if self.light {
            rgba(35, 57, 83, 31)
        } else {
            rgba(223, 237, 255, 37)
        }
    }
}

fn toggle_panel(open: Option<Island>, clicked: Island) -> Option<Island> {
    (open != Some(clicked)).then_some(clicked)
}

fn available_panel(open: Option<Island>, music: bool, usage: bool, volume: bool) -> Option<Island> {
    open.filter(|island| match island {
        Island::Music => music,
        Island::Usage => usage,
        Island::Volume => volume,
    })
}

fn trigger_layout(
    bounds: Span,
    center: f32,
    scale: f32,
    music: bool,
    providers: usize,
) -> [(Island, Option<Span>); 2] {
    let px = |v: f32| (v * scale).round();
    let mut result = [(Island::Music, None), (Island::Usage, None)];
    let gap = if music && providers > 0 { px(8.0) } else { 0.0 };
    let music_width = if music { px(214.0) } else { 0.0 };
    let usage_width = match providers {
        0 => 0.0,
        1 => px(ISLAND_SINGLE_WIDTH),
        count => px(134.0 * count as f32),
    };
    let total = music_width + usage_width;
    let available = (bounds.width() - gap).min(total);
    if total == 0.0 || available < px(if gap > 0.0 { 85.0 } else { 42.0 }) {
        return result;
    }
    let music_width = if gap > 0.0 {
        (available * music_width / total)
            .round()
            .clamp(px(42.0), available - px(42.0))
    } else if music {
        available
    } else {
        0.0
    };
    let left = (center - (available + gap) / 2.0)
        .clamp(
            bounds.left,
            (bounds.right - available - gap).max(bounds.left),
        )
        .round();
    if music {
        result[0].1 = Some(Span {
            left,
            right: left + music_width,
        });
    }
    if providers > 0 {
        result[1].1 = Some(Span {
            left: left + music_width + gap,
            right: left + available + gap,
        });
    }
    result
}

fn bubble_trigger_layout(
    bounds: Span,
    scale: f32,
    music_width: Option<f32>,
    providers: usize,
) -> [(Island, Option<Span>); 2] {
    let px = |v: f32| (v * scale).round();
    let mut result = [(Island::Music, None), (Island::Usage, None)];
    let music = music_width.is_some();
    let gap = if music && providers > 0 { px(8.0) } else { 0.0 };
    let music_width = music_width
        .map(|width| width.clamp(px(36.0), px(BUBBLE_MUSIC_WIDTH)))
        .unwrap_or(0.0);
    let usage_width = if providers > 0 {
        px(BUBBLE_USAGE_PADDING + BUBBLE_PROVIDER_WIDTH * providers as f32)
    } else {
        0.0
    };
    let total = music_width + usage_width;
    let available = (bounds.width() - gap).min(total);
    if total == 0.0 || available < px(if gap > 0.0 { 72.0 } else { 36.0 }) {
        return result;
    }
    let music_width = if gap > 0.0 {
        (available * music_width / total)
            .round()
            .clamp(px(36.0), available - px(36.0))
    } else if music {
        available
    } else {
        0.0
    };
    let left = (bounds.right - available - gap).max(bounds.left).round();
    if music {
        result[0].1 = Some(Span {
            left,
            right: left + music_width,
        });
    }
    if providers > 0 {
        result[1].1 = Some(Span {
            left: left + music_width + gap,
            right: left + available + gap,
        });
    }
    result
}

fn panel_span(trigger: Span, screen_width: f32, desired: f32) -> Span {
    let width = desired.max(trigger.width()).min(screen_width);
    let left = ((trigger.left + trigger.right - width) / 2.0)
        .clamp(0.0, screen_width - width)
        .round();
    Span {
        left,
        right: left + width,
    }
}

fn bubble_panel_span(anchor: Span, screen_width: f32, desired: f32) -> Span {
    let width = desired.max(anchor.width()).min(screen_width);
    let left = (anchor.right - width)
        .clamp(0.0, screen_width - width)
        .round();
    Span {
        left,
        right: left + width,
    }
}

type IslandProvider<'a> = (Provider, &'a ProviderUsage, Color);

fn island_providers(look: &Look) -> Vec<IslandProvider<'_>> {
    Provider::ALL
        .into_iter()
        .filter(|provider| look.active_providers.has(*provider))
        .map(|provider| {
            let accent = match provider {
                Provider::Claude => rgba(217, 119, 87, 255),
                Provider::Codex => rgba(135, 190, 245, 255),
                Provider::OpenCode => rgba(132, 196, 166, 255),
                Provider::Gemini => rgba(111, 146, 255, 255),
                Provider::Zai => rgba(79, 110, 247, 255),
            };
            (provider, look.usage.get(provider), accent)
        })
        .collect()
}

/// Grows a just-opened island panel down and out of the notch, with a small
/// overshoot that settles, like the iPhone's Dynamic Island. `center_x` is
/// the middle of the clicked trigger and `from_width` the panel's starting
/// width as a share of its full width. `progress` (0–1) starts it part way,
/// to carry on a pop whose panel was rebuilt. The compositor runs it on its
/// own, so the dock draws nothing per frame, and it ends at the panel's
/// resting state.
fn pop_panel(
    c: &Compositor,
    group: &ContainerVisual,
    center_x: f32,
    from_width: f32,
    progress: f32,
) -> Result<()> {
    let duration = TimeSpan {
        Duration: i64::from(PANEL_POP_MS) * 10_000,
    };
    group.SetCenterPoint(Vector3::new(center_x, 0.0, 0.0))?;
    // Ease out with a slight overshoot (the second control point's y > 1).
    let spring =
        c.CreateCubicBezierEasingFunction(Vector2::new(0.3, 1.2), Vector2::new(0.45, 1.0))?;
    let grow = c.CreateVector3KeyFrameAnimation()?;
    grow.SetDuration(duration)?;
    grow.InsertKeyFrame(
        0.0,
        Vector3::new(from_width.clamp(0.2, 1.0), PANEL_POP_START_HEIGHT, 1.0),
    )?;
    grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(1.0, 1.0, 1.0), &spring)?;
    let linear = c.CreateLinearEasingFunction()?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(duration)?;
    fade.InsertKeyFrame(0.0, 0.0)?;
    fade.InsertKeyFrameWithEasingFunction(PANEL_POP_FADE, 1.0, &linear)?;
    fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &linear)?;
    group.StartAnimation(h!("Scale"), &grow)?;
    group.StartAnimation(h!("Opacity"), &fade)?;
    if progress > 0.0 {
        for property in [h!("Scale"), h!("Opacity")] {
            group
                .TryGetAnimationController(property)?
                .SetProgress(progress)?;
        }
    }
    Ok(())
}

/// The player's ink as a colour (white on the dark notch, near-black on the
/// light one), at `alpha`.
fn player_ink(geometry: IslandGeometry, alpha: u8) -> Color {
    if geometry.light {
        rgba(20, 22, 26, alpha)
    } else {
        rgba(255, 255, 255, alpha)
    }
}

/// A line of text at `(x, y)`. Longer than `available`, it scrolls as on
/// iOS: it rests, glides left until a second copy takes its place, and
/// starts over. The compositor runs the loop; nothing is redrawn.
#[expect(
    clippy::too_many_arguments,
    reason = "Placement, clip width and look of one line of text"
)]
fn marquee(
    c: &Compositor,
    layers: &VisualCollection,
    label: &LabelBrush,
    x: f32,
    y: f32,
    available: f32,
    opacity: f32,
    scale: f32,
) -> Result<()> {
    if label.width <= available {
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x,
            y,
            label.width,
            label.height,
        )?
        .SetOpacity(opacity)?;
        return Ok(());
    }
    let window = c.CreateContainerVisual()?;
    window.SetSize(Vector2::new(available, label.height))?;
    window.SetOffset(Vector3::new(x, y, 0.0))?;
    window.SetClip(&c.CreateInsetClip()?)?;
    window.SetOpacity(opacity)?;
    let strip = c.CreateContainerVisual()?;
    let travel = label.width + (32.0 * scale).round();
    strip.SetSize(Vector2::new(travel + label.width, label.height))?;
    let copies = strip.Children()?;
    for left in [0.0, travel] {
        add_visual(
            c,
            &copies,
            &label.brush.cast()?,
            left,
            0.0,
            label.width,
            label.height,
        )?;
    }
    window.Children()?.InsertAtTop(&strip)?;
    layers.InsertAtTop(&window)?;
    // About 30 logical pixels a second, after a rest of two and a half.
    let rest = 2.5_f32;
    let seconds = rest + travel / (30.0 * scale);
    let slide = c.CreateScalarKeyFrameAnimation()?;
    let linear = c.CreateLinearEasingFunction()?;
    slide.InsertKeyFrameWithEasingFunction(0.0, 0.0, &linear)?;
    slide.InsertKeyFrameWithEasingFunction(rest / seconds, 0.0, &linear)?;
    slide.InsertKeyFrameWithEasingFunction(1.0, -travel, &linear)?;
    slide.SetDuration(TimeSpan {
        Duration: (seconds * 10_000_000.0) as i64,
    })?;
    slide.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    strip.StartAnimation(h!("Offset.X"), &slide)?;
    Ok(())
}

/// How far along a motion started at `since` is at `now` (0–1 and beyond).
fn motion_progress(since: Instant, now: Instant, ms: u32) -> f32 {
    now.duration_since(since).as_secs_f32() * 1000.0 / ms as f32
}

/// Starts `animation` on `property` of `target`, `progress` of the way in.
fn start_at(
    target: &impl Interface,
    property: &HSTRING,
    animation: &CompositionAnimation,
    progress: f32,
) -> Result<()> {
    let object: CompositionObject = target.cast()?;
    object.StartAnimation(property, animation)?;
    if progress > 0.0 {
        object
            .TryGetAnimationController(property)?
            .SetProgress(progress.min(1.0))?;
    }
    Ok(())
}

fn duration_ms(ms: u32) -> TimeSpan {
    TimeSpan {
        Duration: i64::from(ms) * 10_000,
    }
}

/// A solid media symbol in `color`, `size` square at `(x, y)`, scaling
/// about its centre. Not yet in any layer.
fn media_symbol_visual(
    gfx: &Gfx,
    symbol: MediaSymbol,
    size: f32,
    color: Color,
    x: f32,
    y: f32,
) -> Result<SpriteVisual> {
    let c = &gfx.compositor;
    let brush = c.CreateMaskBrush()?;
    brush.SetSource(&c.CreateColorBrushWithColor(color)?)?;
    brush.SetMask(&gfx.media_symbol(symbol, size)?)?;
    let visual = c.CreateSpriteVisual()?;
    visual.SetBrush(&brush)?;
    visual.SetSize(Vector2::new(size, size))?;
    visual.SetOffset(Vector3::new(x, y, 0.0))?;
    visual.SetCenterPoint(Vector3::new(size / 2.0, size / 2.0, 0.0))?;
    Ok(visual)
}

/// Play turning into pause or back, as iOS swaps them: the old symbol
/// shrinks and fades as the new one grows in with a slight bounce.
fn swap_symbols(
    c: &Compositor,
    old: &SpriteVisual,
    new: &SpriteVisual,
    progress: f32,
) -> Result<()> {
    let duration = duration_ms(PLAY_MORPH_MS);
    let away = c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(1.0, 1.0))?;
    let bounce =
        c.CreateCubicBezierEasingFunction(Vector2::new(0.34, 1.4), Vector2::new(0.64, 1.0))?;
    let shrink = c.CreateVector3KeyFrameAnimation()?;
    shrink.SetDuration(duration)?;
    shrink.InsertKeyFrame(0.0, Vector3::new(1.0, 1.0, 1.0))?;
    shrink.InsertKeyFrameWithEasingFunction(0.5, Vector3::new(0.4, 0.4, 1.0), &away)?;
    shrink.InsertKeyFrame(1.0, Vector3::new(0.4, 0.4, 1.0))?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(duration)?;
    fade.InsertKeyFrame(0.0, 1.0)?;
    fade.InsertKeyFrameWithEasingFunction(0.4, 0.0, &away)?;
    fade.InsertKeyFrame(1.0, 0.0)?;
    let grow = c.CreateVector3KeyFrameAnimation()?;
    grow.SetDuration(duration)?;
    grow.InsertKeyFrame(0.0, Vector3::new(0.4, 0.4, 1.0))?;
    grow.InsertKeyFrame(0.15, Vector3::new(0.4, 0.4, 1.0))?;
    grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(1.0, 1.0, 1.0), &bounce)?;
    let show = c.CreateScalarKeyFrameAnimation()?;
    show.SetDuration(duration)?;
    show.InsertKeyFrame(0.0, 0.0)?;
    show.InsertKeyFrame(0.15, 0.0)?;
    show.InsertKeyFrame(0.55, 1.0)?;
    show.InsertKeyFrame(1.0, 1.0)?;
    start_at(old, h!("Scale"), &shrink.cast()?, progress)?;
    start_at(old, h!("Opacity"), &fade.cast()?, progress)?;
    start_at(new, h!("Scale"), &grow.cast()?, progress)?;
    start_at(new, h!("Opacity"), &show.cast()?, progress)?;
    Ok(())
}

/// The player's movements that outlive one draw: the sound bars, a press
/// on a control, play and pause swapping, and sliding to another app.
#[derive(Default)]
struct PlayerMotion {
    /// The player's layer from the last draw, to slide it away.
    visual: Option<ContainerVisual>,
    /// Each control's symbol and the circle that lights behind it.
    controls: Vec<(MediaControl, SpriteVisual, ShapeVisual)>,
    waveform: Option<Waveform>,
    /// The app and whether it played, at the last draw.
    last: Option<(u64, bool)>,
    /// Play and pause swapped then.
    morph: Option<Instant>,
    /// A control pressed then.
    bump: Option<(MediaControl, Instant)>,
    slide: Option<Slide>,
    scale: f32,
    /// The page dot lit at the last draw, and the bright dot slipping from
    /// another place (its x) since then.
    dot: Option<usize>,
    dot_move: Option<(f32, Instant)>,
}

/// The lines' pictures, and what they were drawn for.
struct LyricsLabels {
    sheet: Arc<lyrics::Sheet>,
    width: f32,
    scale: f32,
    light: bool,
    labels: Vec<LabelBrush>,
}

/// The lyrics on screen: the strip that scrolls, each line's place in it
/// (its top and height), and the one lit (`None` until shown at all).
struct LyricsView {
    sheet: Arc<lyrics::Sheet>,
    strip: ContainerVisual,
    lines: Vec<(SpriteVisual, f32, f32)>,
    content: f32,
    height: f32,
    current: Option<Option<usize>>,
    shift: SpriteVisual,
    geometry: IslandGeometry,
    row: f32,
}

impl LyricsView {
    /// Lights `line` and scrolls it to just above the middle.
    fn show(&mut self, c: &Compositor, line: Option<usize>) -> Result<()> {
        if self.current == Some(line) {
            return Ok(());
        }
        let first = self.current.is_none();
        let previous = self.current.flatten();
        self.current = Some(line);
        let offset = line
            .and_then(|line| self.lines.get(line))
            .map_or(0.0, |(_, top, height)| {
                (top + height / 2.0 - self.height * 0.42)
                    .clamp(0.0, (self.content - self.height).max(0.0))
            });
        let target = -offset.round();
        if first || !system::animations_enabled() {
            // Just drawn: already where it belongs.
            self.strip.StopAnimation(h!("Offset.Y"))?;
            self.strip.SetOffset(Vector3::new(0.0, target, 0.0))?;
            for (index, (visual, ..)) in self.lines.iter().enumerate() {
                visual.StopAnimation(h!("Opacity"))?;
                visual.SetOpacity(if Some(index) == line { 1.0 } else { LYRICS_DIM })?;
            }
            return Ok(());
        }
        // From wherever it is now, as the lines may come quickly.
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.25, 0.1), Vector2::new(0.2, 1.0))?;
        let glide = |to: f32| -> Result<CompositionAnimation> {
            let animation = c.CreateScalarKeyFrameAnimation()?;
            animation.SetDuration(duration_ms(LYRICS_MOVE_MS))?;
            animation.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            Ok(animation.cast()?)
        };
        self.strip.StartAnimation(h!("Offset.Y"), &glide(target)?)?;
        for (line, to) in [(previous, LYRICS_DIM), (line, 1.0)] {
            if let Some((visual, ..)) = line.and_then(|line| self.lines.get(line)) {
                visual.StartAnimation(h!("Opacity"), &glide(to)?)?;
            }
        }
        Ok(())
    }

    /// How much later the lines show, between its two buttons.
    fn paint_shift(&self, gfx: &Gfx) -> Result<()> {
        let geometry = self.geometry;
        let seconds = f64::from(self.sheet.shift_ms()) / 1000.0;
        let text = if self.sheet.shift_ms() == 0 {
            "0 s".to_owned()
        } else {
            format!("{seconds:+.2} s").replace('-', "\u{2212}")
        };
        let label = gfx.text_brush_sized(&text, geometry.scale, 11.0, false, geometry.ink())?;
        self.shift
            .SetBrush(&label.brush.cast::<CompositionBrush>()?)?;
        self.shift
            .SetSize(Vector2::new(label.width, label.height))?;
        self.shift.SetOffset(Vector3::new(
            ((geometry.width - label.width) / 2.0).round(),
            (self.row - label.height / 2.0).round(),
            0.0,
        ))?;
        Ok(())
    }
}

/// The line being sung, in the bar: the window it shows through, and the
/// text in it (`current` as in `LyricsView`).
struct LiveLine {
    /// All of it, the microphone too, up to the middle of the island.
    stage: ContainerVisual,
    sheet: Arc<lyrics::Sheet>,
    window: ContainerVisual,
    width: f32,
    height: f32,
    geometry: IslandGeometry,
    button: ContainerVisual,
    clip: InsetClip,
    covered: f32,
    mic: ContainerVisual,
    /// Clickable only while it is out.
    mic_hit: IslandHit,
    mic_home: f32,
    mic_hidden: f32,
    current: Option<Option<usize>>,
    text: Option<SpriteVisual>,
}

/// The line at its place in the bar (`home`) or behind the island, and on
/// its way between them while `progress` is below 1.
fn place_live_line(
    c: &Compositor,
    pill: &ContainerVisual,
    home: f32,
    hidden_at: f32,
    tucked: bool,
    progress: f32,
) -> Result<()> {
    let (from, to) = if tucked {
        (home, hidden_at)
    } else {
        (hidden_at, home)
    };
    pill.SetOffset(Vector3::new(to, 0.0, 0.0))?;
    pill.SetOpacity(if tucked { 0.0 } else { 1.0 })?;
    if progress >= 1.0 {
        return Ok(());
    }
    let linear = c.CreateLinearEasingFunction()?;
    let glide =
        c.CreateCubicBezierEasingFunction(Vector2::new(0.45, 0.0), Vector2::new(0.15, 1.0))?;
    let slide = c.CreateScalarKeyFrameAnimation()?;
    slide.SetDuration(duration_ms(LIVE_TUCK_MS))?;
    slide.InsertKeyFrame(0.0, from)?;
    slide.InsertKeyFrameWithEasingFunction(1.0, to, &glide)?;
    let show = c.CreateScalarKeyFrameAnimation()?;
    show.SetDuration(duration_ms(LIVE_TUCK_MS))?;
    show.InsertKeyFrame(0.0, 1.0)?;
    show.InsertKeyFrameWithEasingFunction(0.99, 1.0, &linear)?;
    show.InsertKeyFrameWithEasingFunction(1.0, if tucked { 0.0 } else { 1.0 }, &linear)?;
    start_at(pill, h!("Offset.X"), &slide.cast()?, progress)?;
    start_at(pill, h!("Opacity"), &show.cast()?, progress)
}

/// The microphone out from behind the island with a slight bounce, or back
/// behind it; from where it is now unless `from` says otherwise.
fn slide_mic(
    c: &Compositor,
    mic: &ContainerVisual,
    from: Option<f32>,
    to: f32,
    out: bool,
) -> Result<()> {
    let ms = if out { LIVE_MIC_OUT_MS } else { LIVE_MIC_IN_MS };
    let ease = if out {
        c.CreateCubicBezierEasingFunction(Vector2::new(0.3, 1.25), Vector2::new(0.55, 1.0))?
    } else {
        c.CreateCubicBezierEasingFunction(Vector2::new(0.5, 0.0), Vector2::new(0.8, 0.6))?
    };
    let slide = c.CreateScalarKeyFrameAnimation()?;
    slide.SetDuration(duration_ms(ms))?;
    match from {
        Some(from) => slide.InsertKeyFrame(0.0, from)?,
        None => slide.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?,
    }
    slide.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
    mic.StartAnimation(h!("Offset.X"), &slide)?;
    let linear = c.CreateLinearEasingFunction()?;
    let show = c.CreateScalarKeyFrameAnimation()?;
    show.SetDuration(duration_ms(ms))?;
    show.InsertKeyFrame(0.0, 1.0)?;
    show.InsertKeyFrameWithEasingFunction(0.97, 1.0, &linear)?;
    show.InsertKeyFrameWithEasingFunction(1.0, if out { 1.0 } else { 0.0 }, &linear)?;
    mic.StartAnimation(h!("Opacity"), &show)?;
    Ok(())
}

impl LiveLine {
    /// Shows `line`, sung for the next `left_ms` if known: it slides in as
    /// the one before slides out, and a long one glides along as it is sung.
    fn show(&mut self, gfx: &Gfx, line: Option<usize>, left_ms: Option<i64>) -> Result<()> {
        if self.current == Some(line) {
            return Ok(());
        }
        let moving = self.current.is_some() && system::animations_enabled();
        self.current = Some(line);
        let c = &gfx.compositor;
        let words = line
            .and_then(|line| self.sheet.lines.get(line))
            .map_or("", |line| line.text.as_str());
        let words = if words.is_empty() { "\u{266A}" } else { words };
        let geometry = self.geometry;
        let label = gfx.text_brush_fitted(
            words,
            geometry.scale,
            13.0,
            true,
            geometry.ink(),
            geometry.px(MARQUEE_MAX),
        )?;
        let layers = self.window.Children()?;
        let before = self.text.take();
        layers.RemoveAll()?;
        let overflow = (label.width - self.width).max(0.0);
        let x = ((self.width - label.width) / 2.0).round().max(0.0);
        let y = ((self.height - label.height) / 2.0).round();
        let text = add_visual(
            c,
            &layers,
            &label.brush.cast()?,
            x,
            y,
            label.width,
            label.height,
        )?;
        text.SetOpacity(0.92)?;
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.25, 0.1), Vector2::new(0.2, 1.0))?;
        let glide = |from: f32, to: f32| -> Result<CompositionAnimation> {
            let animation = c.CreateScalarKeyFrameAnimation()?;
            animation.SetDuration(duration_ms(LIVE_MOVE_MS))?;
            animation.InsertKeyFrame(0.0, from)?;
            animation.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            Ok(animation.cast()?)
        };
        if moving {
            let slide = geometry.px(LIVE_SLIDE);
            if let Some(before) = before {
                layers.InsertAtTop(&before)?;
                let from = before.Offset()?.Y;
                before.StartAnimation(h!("Offset.Y"), &glide(from, from - slide)?)?;
                before.StartAnimation(h!("Opacity"), &glide(0.92, 0.0)?)?;
            }
            text.StartAnimation(h!("Offset.Y"), &glide(y + slide, y)?)?;
            text.StartAnimation(h!("Opacity"), &glide(0.0, 0.92)?)?;
        }
        if overflow > 0.0
            && let Some(left_ms) = left_ms
        {
            // Read from the left first, and all of it seen before the end.
            let along = c.CreateScalarKeyFrameAnimation()?;
            let linear = c.CreateLinearEasingFunction()?;
            along.SetDuration(duration_ms(left_ms.clamp(600, 12_000) as u32))?;
            along.InsertKeyFrameWithEasingFunction(0.0, x, &linear)?;
            along.InsertKeyFrameWithEasingFunction(0.22, x, &linear)?;
            along.InsertKeyFrameWithEasingFunction(0.85, x - overflow, &linear)?;
            along.InsertKeyFrameWithEasingFunction(1.0, x - overflow, &linear)?;
            text.StartAnimation(h!("Offset.X"), &along)?;
        }
        self.text = Some(text);
        Ok(())
    }
}

/// The output menu's row highlight: the wash, each row's place in the
/// window (left, top, right, bottom) and in the menu (its top), and the
/// row lit now.
struct OutputHover {
    highlight: ShapeVisual,
    rows: Vec<(f32, f32, f32, f32, f32)>,
    current: Option<usize>,
}

/// Moving from one app's player to another's.
struct Slide {
    /// 1 to the next app (the old one leaves to the left), -1 back.
    direction: f32,
    since: Instant,
    from: u64,
    /// When the new app's player arrived and began sliding in.
    entered: Option<Instant>,
}

impl PlayerMotion {
    fn waveform(
        &mut self,
        c: &Compositor,
        scale: f32,
        width: f32,
        height: f32,
        color: Color,
    ) -> Result<&mut Waveform> {
        self.scale = scale;
        let key = (scale.to_bits(), width.to_bits(), color);
        if self
            .waveform
            .as_ref()
            .is_none_or(|waveform| waveform.key != key)
        {
            self.waveform = Some(Waveform::new(c, key, width, height, color)?);
        }
        self.waveform
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("sound bars missing"))
    }

    /// A press on `control`: it dips and springs back, a soft circle
    /// lighting behind it; back and forward also nudge their way.
    fn bump_control(
        &self,
        c: &Compositor,
        control: MediaControl,
        progress: f32,
        scale: f32,
    ) -> Result<()> {
        let Some((_, symbol, highlight)) =
            self.controls.iter().find(|(which, ..)| *which == control)
        else {
            return Ok(());
        };
        let duration = duration_ms(BUMP_MS);
        let press = c.CreateVector3KeyFrameAnimation()?;
        press.SetDuration(duration)?;
        press.InsertKeyFrame(0.0, Vector3::new(1.0, 1.0, 1.0))?;
        press.InsertKeyFrame(0.3, Vector3::new(0.8, 0.8, 1.0))?;
        press.InsertKeyFrame(0.7, Vector3::new(1.05, 1.05, 1.0))?;
        press.InsertKeyFrame(1.0, Vector3::new(1.0, 1.0, 1.0))?;
        start_at(symbol, h!("Scale"), &press.cast()?, progress)?;
        let lit = c.CreateScalarKeyFrameAnimation()?;
        lit.SetDuration(duration)?;
        lit.InsertKeyFrame(0.0, 0.0)?;
        lit.InsertKeyFrame(0.25, 1.0)?;
        lit.InsertKeyFrame(1.0, 0.0)?;
        start_at(highlight, h!("Opacity"), &lit.cast()?, progress)?;
        let nudge = match control {
            MediaControl::Next => 4.0,
            MediaControl::Previous => -4.0,
            _ => 0.0,
        } * scale;
        if nudge != 0.0 {
            let base = symbol.Offset()?.X;
            let shift = c.CreateScalarKeyFrameAnimation()?;
            shift.SetDuration(duration)?;
            shift.InsertKeyFrame(0.0, base)?;
            shift.InsertKeyFrame(0.3, base + nudge)?;
            shift.InsertKeyFrame(1.0, base)?;
            start_at(symbol, h!("Offset.X"), &shift.cast()?, progress)?;
        }
        Ok(())
    }

    /// Switching to the app after (`direction` 1) or before (-1) `from`:
    /// the player slides out now, the new one slides in when it arrives.
    fn start_slide(&mut self, direction: f32, from: u64) -> Result<()> {
        self.slide = Some(Slide {
            direction,
            since: Instant::now(),
            from,
            entered: None,
        });
        let Some(visual) = &self.visual else {
            return Ok(());
        };
        let c = visual.Compositor()?;
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(1.0, 1.0))?;
        let out = c.CreateScalarKeyFrameAnimation()?;
        out.SetDuration(duration_ms(SLIDE_OUT_MS))?;
        out.InsertKeyFrame(0.0, 0.0)?;
        out.InsertKeyFrameWithEasingFunction(1.0, -direction * SLIDE_DISTANCE * self.scale, &ease)?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration_ms(SLIDE_OUT_MS))?;
        fade.InsertKeyFrame(0.0, 1.0)?;
        fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
        visual.StartAnimation(h!("Offset.X"), &out)?;
        visual.StartAnimation(h!("Opacity"), &fade)?;
        Ok(())
    }

    /// The new player's layer, for the app now `current`: slides in if a
    /// switch to it is under way, stays out of sight while the old app
    /// still shows during one.
    fn slide_in(
        &mut self,
        c: &Compositor,
        player: &ContainerVisual,
        current: u64,
        scale: f32,
        now: Instant,
    ) -> Result<()> {
        let Some(slide) = &mut self.slide else {
            return Ok(());
        };
        let distance = SLIDE_DISTANCE * scale;
        if current == slide.from {
            // Not switched yet; give up waiting after a moment.
            if now.duration_since(slide.since) < Duration::from_millis(700) {
                player.SetOpacity(0.0)?;
                player.SetOffset(Vector3::new(-slide.direction * distance, 0.0, 0.0))?;
            } else {
                self.slide = None;
            }
            return Ok(());
        }
        let entered = *slide.entered.get_or_insert(now);
        let progress = motion_progress(entered, now, SLIDE_IN_MS);
        if progress >= 1.0 {
            self.slide = None;
            return Ok(());
        }
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?;
        let move_in = c.CreateScalarKeyFrameAnimation()?;
        move_in.SetDuration(duration_ms(SLIDE_IN_MS))?;
        move_in.InsertKeyFrame(0.0, slide.direction * distance)?;
        move_in.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration_ms(SLIDE_IN_MS))?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
        start_at(player, h!("Offset.X"), &move_in.cast()?, progress)?;
        start_at(player, h!("Opacity"), &fade.cast()?, progress)?;
        Ok(())
    }
}

/// The little sound bars beside the title. Kept from draw to draw, so they
/// ease between bouncing (playing) and resting (paused) instead of jumping.
struct Waveform {
    container: ContainerVisual,
    /// Each bar, its resting height (share of the tallest) and loop length.
    bars: Vec<(SpriteVisual, f32, f32)>,
    playing: Option<bool>,
    key: (u32, u32, Color),
}

impl Waveform {
    fn new(
        c: &Compositor,
        key: (u32, u32, Color),
        width: f32,
        height: f32,
        color: Color,
    ) -> Result<Self> {
        const BARS: [(f32, f32); 5] = [
            (0.4, 0.9),
            (0.75, 1.15),
            (1.0, 0.8),
            (0.65, 1.3),
            (0.45, 1.0),
        ];
        let scale = f32::from_bits(key.0);
        let bar = (2.5 * scale).round().max(2.0);
        let gap = ((width - 5.0 * bar) / 4.0).max(1.0);
        let container = c.CreateContainerVisual()?;
        container.SetSize(Vector2::new(width, height))?;
        let brush = c.CreateColorBrushWithColor(color)?;
        let mut bars = Vec::new();
        for (index, (rest, seconds)) in BARS.into_iter().enumerate() {
            let visual = c.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            visual.SetSize(Vector2::new(bar, height))?;
            visual.SetOffset(Vector3::new((index as f32 * (bar + gap)).round(), 0.0, 0.0))?;
            visual.SetCenterPoint(Vector3::new(bar / 2.0, height / 2.0, 0.0))?;
            let outline = c.CreateRoundedRectangleGeometry()?;
            outline.SetSize(Vector2::new(bar, height))?;
            outline.SetCornerRadius(Vector2::new(bar / 2.0, bar / 2.0))?;
            visual.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
            visual.SetScale(Vector3::new(1.0, still_height(rest), 1.0))?;
            container.Children()?.InsertAtTop(&visual)?;
            bars.push((visual, rest, seconds));
        }
        Ok(Self {
            container,
            bars,
            playing: None,
            key,
        })
    }

    /// Moves the bars into this draw's layers, at `(x, y)`.
    fn place(&self, layers: &VisualCollection, x: f32, y: f32) -> Result<()> {
        if let Ok(parent) = self.container.Parent()
            && let Ok(children) = parent.Children()
        {
            let _ = children.Remove(&self.container);
        }
        self.container
            .SetOffset(Vector3::new(x.round(), y.round(), 0.0))?;
        layers.InsertAtTop(&self.container)?;
        Ok(())
    }

    fn set_playing(&mut self, c: &Compositor, playing: bool) -> Result<()> {
        if self.playing == Some(playing) {
            return Ok(()); // Already bouncing, or resting.
        }
        let first = self.playing.is_none();
        self.playing = Some(playing);
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?;
        for (bar, rest, seconds) in &self.bars {
            if playing {
                // Each loop leaves from and returns to where the bar is,
                // so starting from rest has no jump.
                let bounce = c.CreateScalarKeyFrameAnimation()?;
                bounce.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
                bounce.InsertKeyFrame(0.25, *rest)?;
                bounce.InsertKeyFrame(0.5, 0.45)?;
                bounce.InsertKeyFrame(0.75, (rest + 0.35).min(1.0))?;
                bounce.InsertExpressionKeyFrame(1.0, h!("this.StartingValue"))?;
                bounce.SetDuration(TimeSpan {
                    Duration: (seconds * 10_000_000.0) as i64,
                })?;
                bounce.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                bar.StartAnimation(h!("Scale.Y"), &bounce)?;
            } else if !first {
                // From wherever the bounce was, down to rest.
                let settle = c.CreateScalarKeyFrameAnimation()?;
                settle.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
                settle.InsertKeyFrameWithEasingFunction(1.0, still_height(*rest), &ease)?;
                settle.SetDuration(duration_ms(WAVE_SETTLE_MS))?;
                bar.StartAnimation(h!("Scale.Y"), &settle)?;
            }
        }
        Ok(())
    }
}

/// A sound bar's height while paused, as a share of the tallest.
fn still_height(rest: f32) -> f32 {
    (rest * 0.5).max(0.2)
}

/// The notch's colour, solid: the panel it grows into is the same shape.
fn notch_fill(look: &Look) -> Color {
    island_fill(look.light, look.glass, look.widgets.oled_notch)
}

/// The bubble's colour, solid, for the microphone tab beside it.
fn bubble_fill(look: &Look) -> Color {
    island_fill(look.light, look.glass, false)
}

/// `oled` is pure black, so an OLED display turns those pixels off; it says
/// nothing about the light look.
fn island_fill(light: bool, glass: bool, oled: bool) -> Color {
    match (light, glass, oled) {
        (true, _, _) => rgba(247, 249, 252, 255),
        (false, _, true) => rgba(0, 0, 0, 255),
        (false, true, false) => rgba(7, 9, 13, 255),
        (false, false, false) => rgba(10, 12, 17, 255),
    }
}

/// The notch's body in the bar (inside its flared shoulders, as
/// `Gfx::island_mask` draws it), in window pixels.
#[derive(Clone, Copy)]
struct NotchBody {
    left: f32,
    width: f32,
    height: f32,
    radius: f32,
    /// The flared corners' size, where the notch meets the bar.
    shoulder: f32,
}

impl NotchBody {
    fn new(triggers: Span, bar_height: f32, scale: f32) -> Self {
        let width = triggers.width();
        let shoulder = (12.0 * scale).min(width / 5.0).min(bar_height / 2.0);
        let radius = (22.0 * scale)
            .min(width / 2.0 - shoulder)
            .min(bar_height - shoulder)
            .max(0.0);
        Self {
            left: triggers.left + shoulder,
            width: (width - 2.0 * shoulder).max(1.0),
            height: bar_height,
            radius,
            shoulder,
        }
    }
}

/// A panel drawn as the notch grown big: one solid shape hanging from the
/// top of the screen, through the bar, to the panel's bottom. Its outline
/// (a rounded rectangle whose top corners sit above the screen) is what
/// animates, so the content inside is never squashed.
struct NotchShape {
    outline: CompositionRoundedRectangleGeometry,
    content: ContainerVisual,
    /// Where the shape starts in the window.
    left: f32,
    width: f32,
    /// From the top of the screen to the panel's bottom.
    height: f32,
    radius: f32,
    /// Where the content sits in the shape, and how far it drops in from.
    content_top: f32,
    lift: f32,
    /// The notch's curved shoulders, which flare into the bar at the top
    /// corners and ride along with the edges as the shape grows.
    shoulders: [SpriteVisual; 2],
    shoulder: f32,
    /// With frosted glass: a layer in the notch's black over the glass.
    /// It starts the opening as the notch itself and melts into the glass,
    /// and covers it again as it closes. The shoulders fade with it.
    veil: Option<SpriteVisual>,
}

/// The open notch panel, kept from the last build to close it.
struct Morph {
    shape: NotchShape,
    notch: NotchBody,
    capsule: Option<ContainerVisual>,
}

impl NotchShape {
    #[expect(
        clippy::too_many_arguments,
        reason = "The panel's place and size, the notch it grows from, and its material"
    )]
    fn new(
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        height: f32,
        radius: f32,
        fill: Color,
        notch: NotchBody,
        glass: Option<Theme>,
    ) -> Result<Self> {
        let c = &gfx.compositor;
        let left = geometry.left.round();
        // The shoulders are the corners of the notch's own mask, drawn at
        // the bar's height and shown unscaled, one side each.
        let shoulder = notch.shoulder;
        let mask_width = (60.0 * geometry.scale).ceil() + 2.0;
        let fill_brush = c.CreateColorBrushWithColor(fill)?;
        let shoulders = [(0.0, left - shoulder), (1.0, left + geometry.width)].map(|(side, x)| {
            let mask = gfx.island_mask(mask_width, notch.height, geometry.scale)?;
            mask.SetStretch(CompositionStretch::None)?;
            mask.SetHorizontalAlignmentRatio(side)?;
            mask.SetVerticalAlignmentRatio(0.0)?;
            let brush = c.CreateMaskBrush()?;
            brush.SetSource(&fill_brush)?;
            brush.SetMask(&mask)?;
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetBrush(&brush)?;
            sprite.SetSize(Vector2::new(shoulder, shoulder))?;
            sprite.SetOffset(Vector3::new(x, 0.0, 0.0))?;
            layers.InsertAtTop(&sprite)?;
            Ok::<_, anyhow::Error>(sprite)
        });
        let [first, second] = shoulders;
        let shoulders = [first?, second?];
        let full = geometry.top + height;
        let shape = c.CreateContainerVisual()?;
        shape.SetSize(Vector2::new(geometry.width, full))?;
        shape.SetOffset(Vector3::new(left, 0.0, 0.0))?;
        let outline = c.CreateRoundedRectangleGeometry()?;
        outline.SetOffset(Vector2::new(0.0, -radius))?;
        outline.SetSize(Vector2::new(geometry.width, full + radius))?;
        outline.SetCornerRadius(Vector2::new(radius, radius))?;
        shape.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        // Wider and taller than the panel, so the springs' overshoot shows.
        let spare = geometry.px(32.0);
        let (fill_width, fill_height) = (geometry.width + 2.0 * spare, full + spare);
        let veil = match glass {
            Some(theme) => {
                let panel = theme.panel(
                    gfx,
                    Vector2::new(fill_width, fill_height),
                    0.0,
                    geometry.scale,
                )?;
                panel.SetOffset(Vector3::new(-spare, 0.0, 0.0))?;
                shape.Children()?.InsertAtTop(&panel)?;
                let veil = add_visual(
                    c,
                    &shape.Children()?,
                    &c.CreateColorBrushWithColor(fill)?.cast()?,
                    -spare,
                    0.0,
                    fill_width,
                    fill_height,
                )?;
                // At rest the panel is all glass; an animation shows them.
                veil.SetOpacity(0.0)?;
                for shoulder in &shoulders {
                    shoulder.SetOpacity(0.0)?;
                }
                Some(veil)
            }
            None => {
                add_visual(
                    c,
                    &shape.Children()?,
                    &c.CreateColorBrushWithColor(fill)?.cast()?,
                    -spare,
                    0.0,
                    fill_width,
                    fill_height,
                )?;
                None
            }
        };
        let content = c.CreateContainerVisual()?;
        content.SetSize(Vector2::new(geometry.width, height))?;
        content.SetOffset(Vector3::new(0.0, geometry.top, 0.0))?;
        shape.Children()?.InsertAtTop(&content)?;
        layers.InsertAtTop(&shape)?;
        Ok(Self {
            outline,
            content,
            left,
            width: geometry.width,
            height: full,
            radius,
            content_top: geometry.top,
            lift: geometry.px(8.0),
            shoulders,
            shoulder,
            veil,
        })
    }

    /// Grows the outline out of `notch` (`opening`) or back into it, from
    /// `progress` (0–1) of the way, so a rebuild carries a running one on.
    /// Opening, the width leads on a lively spring and the height follows
    /// on a calmer one; closing settles without bouncing. The compositor
    /// runs it at the display's own refresh rate, with nothing redrawn.
    fn animate(
        &self,
        c: &Compositor,
        notch: NotchBody,
        motion: NotchMotion,
        progress: f32,
    ) -> Result<()> {
        const STEPS: u32 = 48;
        let opening = motion == NotchMotion::Open;
        let ms = motion.ms();
        let seconds = ms as f32 / 1000.0;
        let from_left = notch.left - self.left;
        let linear = c.CreateLinearEasingFunction()?;
        let size = c.CreateVector2KeyFrameAnimation()?;
        let offset = c.CreateVector2KeyFrameAnimation()?;
        let corner = c.CreateVector2KeyFrameAnimation()?;
        let left_shoulder = c.CreateScalarKeyFrameAnimation()?;
        let right_shoulder = c.CreateScalarKeyFrameAnimation()?;
        for step in 0..=STEPS {
            let at = step as f32 / STEPS as f32;
            let t = at * seconds;
            let (across, down) = if step == STEPS {
                if opening { (1.0, 1.0) } else { (0.0, 0.0) }
            } else {
                match motion {
                    NotchMotion::Open => (spring(t, 0.6, 20.0), spring(t - 0.04, 0.68, 17.0)),
                    NotchMotion::Close => (1.0 - settle(t, 26.0), 1.0 - settle(t, 30.0)),
                    // Unhurried: the panel lifts away, and the width eases
                    // in a beat behind it.
                    NotchMotion::Drift => (1.0 - settle(t - 0.1, 9.0), 1.0 - settle(t, 11.0)),
                }
            };
            let width = notch.width + (self.width - notch.width) * across;
            let height = notch.height + (self.height - notch.height) * down;
            let radius = notch.radius + (self.radius - notch.radius) * down.clamp(0.0, 1.0);
            size.InsertKeyFrameWithEasingFunction(
                at,
                Vector2::new(width, height + self.radius),
                &linear,
            )?;
            let edge = from_left * (1.0 - across);
            offset.InsertKeyFrameWithEasingFunction(
                at,
                Vector2::new(edge, -self.radius),
                &linear,
            )?;
            left_shoulder.InsertKeyFrameWithEasingFunction(
                at,
                self.left + edge - self.shoulder,
                &linear,
            )?;
            right_shoulder.InsertKeyFrameWithEasingFunction(
                at,
                self.left + edge + width,
                &linear,
            )?;
            corner.InsertKeyFrameWithEasingFunction(at, Vector2::new(radius, radius), &linear)?;
        }
        // The content waits for room, then drops in; closing, it goes first.
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        let drop = c.CreateScalarKeyFrameAnimation()?;
        let (top, lifted) = (self.content_top, self.content_top - self.lift);
        if opening {
            fade.InsertKeyFrame(0.0, 0.0)?;
            fade.InsertKeyFrame(0.3, 0.0)?;
            fade.InsertKeyFrameWithEasingFunction(0.62, 1.0, &ease)?;
            fade.InsertKeyFrame(1.0, 1.0)?;
            drop.InsertKeyFrame(0.0, lifted)?;
            drop.InsertKeyFrame(0.3, lifted)?;
            drop.InsertKeyFrameWithEasingFunction(0.7, top, &ease)?;
            drop.InsertKeyFrame(1.0, top)?;
        } else {
            fade.InsertKeyFrame(0.0, 1.0)?;
            fade.InsertKeyFrameWithEasingFunction(0.3, 0.0, &linear)?;
            fade.InsertKeyFrame(1.0, 0.0)?;
            drop.InsertKeyFrame(0.0, top)?;
            drop.InsertKeyFrameWithEasingFunction(0.3, lifted, &linear)?;
            drop.InsertKeyFrame(1.0, lifted)?;
        }
        let duration = TimeSpan {
            Duration: i64::from(ms) * 10_000,
        };
        for animation in [&size, &offset, &corner] {
            animation.SetDuration(duration)?;
        }
        for animation in [&fade, &drop, &left_shoulder, &right_shoulder] {
            animation.SetDuration(duration)?;
        }
        self.outline.StartAnimation(h!("Size"), &size)?;
        self.outline.StartAnimation(h!("Offset"), &offset)?;
        self.outline.StartAnimation(h!("CornerRadius"), &corner)?;
        self.content.StartAnimation(h!("Opacity"), &fade)?;
        self.content.StartAnimation(h!("Offset.Y"), &drop)?;
        self.shoulders[0].StartAnimation(h!("Offset.X"), &left_shoulder)?;
        self.shoulders[1].StartAnimation(h!("Offset.X"), &right_shoulder)?;
        // Frosted: black like the notch at the start of an opening (and the
        // end of a closing), glass in between.
        let melt = self
            .veil
            .as_ref()
            .map(|_| -> Result<_> {
                let melt = c.CreateScalarKeyFrameAnimation()?;
                melt.SetDuration(duration)?;
                if opening {
                    melt.InsertKeyFrame(0.0, 1.0)?;
                    melt.InsertKeyFrame(0.12, 1.0)?;
                    melt.InsertKeyFrameWithEasingFunction(0.55, 0.0, &ease)?;
                    melt.InsertKeyFrame(1.0, 0.0)?;
                } else {
                    melt.InsertKeyFrame(0.0, 0.0)?;
                    melt.InsertKeyFrameWithEasingFunction(0.8, 1.0, &ease)?;
                    melt.InsertKeyFrame(1.0, 1.0)?;
                }
                Ok(melt)
            })
            .transpose()?;
        let melting: Vec<&SpriteVisual> = match (&self.veil, &melt) {
            (Some(veil), Some(melt)) => {
                let all = [veil, &self.shoulders[0], &self.shoulders[1]];
                for visual in all {
                    visual.StartAnimation(h!("Opacity"), melt)?;
                }
                all.to_vec()
            }
            _ => Vec::new(),
        };
        if progress > 0.0 {
            let progress = progress.min(1.0);
            for shoulder in &self.shoulders {
                shoulder
                    .TryGetAnimationController(h!("Offset.X"))?
                    .SetProgress(progress)?;
            }
            for visual in melting {
                visual
                    .TryGetAnimationController(h!("Opacity"))?
                    .SetProgress(progress)?;
            }
            for property in [h!("Size"), h!("Offset"), h!("CornerRadius")] {
                self.outline
                    .TryGetAnimationController(property)?
                    .SetProgress(progress)?;
            }
            for property in [h!("Opacity"), h!("Offset.Y")] {
                self.content
                    .TryGetAnimationController(property)?
                    .SetProgress(progress)?;
            }
        }
        Ok(())
    }
}

/// An underdamped spring's step response at `t` seconds: 0 at rest, 1 at
/// its target, overshooting a little (more with a lower `damping`).
fn spring(t: f32, damping: f32, omega: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let damped = omega * (1.0 - damping * damping).sqrt();
    let decay = (-damping * omega * t).exp();
    1.0 - decay * ((damped * t).cos() + damping * omega / damped * (damped * t).sin())
}

/// A critically damped spring's step response: no overshoot.
fn settle(t: f32, omega: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    1.0 - (1.0 + omega * t) * (-omega * t).exp()
}

/// Fades a visual out over the first part of a notch closing.
fn fade_out(c: &Compositor, visual: &ContainerVisual, ms: u32, progress: f32) -> Result<()> {
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(TimeSpan {
        Duration: i64::from(ms) * 10_000,
    })?;
    fade.InsertKeyFrame(0.0, 1.0)?;
    fade.InsertKeyFrameWithEasingFunction(0.4, 0.0, &c.CreateLinearEasingFunction()?)?;
    fade.InsertKeyFrame(1.0, 0.0)?;
    visual.StartAnimation(h!("Opacity"), &fade)?;
    if progress > 0.0 {
        visual
            .TryGetAnimationController(h!("Opacity"))?
            .SetProgress(progress.min(1.0))?;
    }
    Ok(())
}

/// A solid rounded surface (the notch's colour), returning its content.
fn solid_surface(
    c: &Compositor,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    height: f32,
    radius: f32,
    fill: Color,
) -> Result<VisualCollection> {
    let size = Vector2::new(geometry.width, height);
    let surface = c.CreateContainerVisual()?;
    surface.SetSize(size)?;
    surface.SetOffset(Vector3::new(geometry.left.round(), geometry.top, 0.0))?;
    let outline = c.CreateRoundedRectangleGeometry()?;
    outline.SetSize(size)?;
    outline.SetCornerRadius(Vector2::new(radius, radius))?;
    surface.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
    let children = surface.Children()?;
    add_visual(
        c,
        &children,
        &c.CreateColorBrushWithColor(fill)?.cast()?,
        0.0,
        0.0,
        geometry.width,
        height,
    )?;
    layers.InsertAtTop(&surface)?;
    Ok(children)
}

fn popup_surface(
    gfx: &Gfx,
    theme: Theme,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    height: f32,
    radius: f32,
) -> Result<VisualCollection> {
    let c = &gfx.compositor;
    let size = Vector2::new(geometry.width, height);
    let panel = theme.panel(gfx, size, radius, geometry.scale)?;
    let popup = c.CreateContainerVisual()?;
    popup.SetSize(size)?;
    popup.SetOffset(Vector3::new(geometry.left.round(), geometry.top, 0.0))?;
    let children = popup.Children()?;
    let mask = c.CreateNineGridBrush()?;
    mask.SetSource(&gfx.rounded_mask(radius)?)?;
    mask.SetInsets(radius.ceil() + 1.0)?;
    children.InsertAtTop(&island_shadow(c, &mask.cast()?, size, geometry)?)?;
    children.InsertAtTop(&panel)?;
    layers.InsertAtTop(&popup)?;
    Ok(children)
}

fn island_shadow(
    c: &Compositor,
    mask: &CompositionBrush,
    size: Vector2,
    geometry: IslandGeometry,
) -> Result<SpriteVisual> {
    let shadow = c.CreateDropShadow()?;
    shadow.SetMask(mask)?;
    shadow.SetBlurRadius(geometry.px(12.0))?;
    shadow.SetOffset(Vector3::new(0.0, geometry.px(5.0), 0.0))?;
    shadow.SetColor(rgba(0, 0, 0, 92))?;
    let host = c.CreateSpriteVisual()?;
    host.SetSize(size)?;
    host.SetShadow(&shadow)?;
    Ok(host)
}

fn island_surface(
    gfx: &Gfx,
    look: &Look,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    island_height: f32,
) -> Result<VisualCollection> {
    let c = &gfx.compositor;
    let px = |v| geometry.px(v);
    let island_left = geometry.left;
    let island_width = geometry.width;
    let scale = geometry.scale;
    let size = Vector2::new(island_width, island_height);
    let island = c.CreateContainerVisual()?;
    island.SetSize(size)?;
    island.SetOffset(Vector3::new(island_left.round(), 0.0, 0.0))?;
    let content = island.Children()?;
    let silhouette = gfx.island_mask(island_width, island_height, scale)?;
    content.InsertAtTop(&island_shadow(c, &silhouette.cast()?, size, geometry)?)?;

    let mut tint = notch_fill(look);
    // Full black lets nothing through.
    let glassy = look.glass && (look.light || !look.widgets.oled_notch);
    if glassy {
        tint.A = if look.light { 243 } else { 242 };
        // The backdrop cannot be used as a mask-brush source. Inset its
        // rounded clip so it stays entirely inside the curved silhouette.
        let inset = (12.0 * scale)
            .min(island_width / 5.0)
            .min(island_height / 2.0);
        let glass_width = island_width - inset * 2.0;
        let glass = c.CreateContainerVisual()?;
        glass.SetSize(Vector2 {
            X: glass_width,
            Y: island_height,
        })?;
        glass.SetOffset(Vector3 {
            X: inset,
            Y: 0.0,
            Z: 0.0,
        })?;
        let outline = c.CreateRoundedRectangleGeometry()?;
        let lift = px(22.0);
        outline.SetSize(Vector2 {
            X: glass_width,
            Y: island_height + lift,
        })?;
        outline.SetOffset(Vector2 { X: 0.0, Y: -lift })?;
        outline.SetCornerRadius(Vector2 { X: lift, Y: lift })?;
        glass.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        add_visual(
            c,
            &glass.Children()?,
            &c.CreateHostBackdropBrush()?.cast()?,
            0.0,
            0.0,
            glass_width,
            island_height,
        )?;
        content.InsertAtTop(&glass)?;
    }
    let masked = c.CreateMaskBrush()?;
    masked.SetSource(&c.CreateColorBrushWithColor(tint)?)?;
    masked.SetMask(&silhouette)?;
    add_visual(
        c,
        &content,
        &masked.cast()?,
        0.0,
        0.0,
        island_width,
        island_height,
    )?;

    layers.InsertAtTop(&island)?;
    Ok(content)
}

fn bubble_surface(
    gfx: &Gfx,
    look: &Look,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    bar_height: f32,
) -> Result<(VisualCollection, f32)> {
    let c = &gfx.compositor;
    let inset_y = geometry.px(BUBBLE_VERTICAL_INSET);
    let pill_height = (bar_height - 2.0 * inset_y).max(1.0);
    let radius = pill_height / 2.0;
    let size = Vector2::new(geometry.width, pill_height);
    let bubble = c.CreateContainerVisual()?;
    bubble.SetSize(size)?;
    bubble.SetOffset(Vector3::new(geometry.left.round(), inset_y, 0.0))?;
    let content = bubble.Children()?;

    let tint = match (look.light, look.glass) {
        (true, true) => rgba(247, 249, 252, 243),
        (false, true) => rgba(7, 9, 13, 242),
        (true, false) => rgba(247, 249, 252, 255),
        (false, false) => rgba(10, 12, 17, 255),
    };
    if look.glass {
        let glass = c.CreateContainerVisual()?;
        glass.SetSize(size)?;
        let outline = c.CreateRoundedRectangleGeometry()?;
        outline.SetSize(size)?;
        outline.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        })?;
        glass.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        add_visual(
            c,
            &glass.Children()?,
            &c.CreateHostBackdropBrush()?.cast()?,
            0.0,
            0.0,
            geometry.width,
            pill_height,
        )?;
        content.InsertAtTop(&glass)?;
    }
    add_rounded_box(
        c,
        &content,
        0.0,
        0.0,
        geometry.width,
        pill_height,
        radius,
        tint,
        None,
    )?;

    layers.InsertAtTop(&bubble)?;
    Ok((content, pill_height))
}

/// Draws the providers in the closed island and returns where each one's
/// figure sits (its centre, from the segment's left edge), for the crab.
/// The moment an AI plan's figure crosses a line worth showing, comparing
/// the previous update with this one: a limit reset to 0 % (after being in
/// use), past 90 %, or at 100 %. Nothing on the first figures after starting,
/// which have nothing to compare with.
fn usage_moment(
    old: &usage::Snapshot,
    new: &usage::Snapshot,
    active: &ActiveProviders,
) -> Option<(Provider, mascot::Act)> {
    Provider::ALL
        .into_iter()
        .filter(|p| active.has(*p))
        .find_map(|provider| {
            let previous = old.get(provider);
            let current = new.get(provider);
            if previous.state != State::Ready || current.state != State::Ready {
                return None;
            }
            let before_window = previous.main_window()?;
            let now_window = current.main_window()?;
            if before_window.minutes != now_window.minutes
                || before_window.label != now_window.label
            {
                return None;
            }
            if let (Some(before), Some(now)) = (previous.fetched_at, current.fetched_at)
                && now <= before
            {
                return None;
            }
            let before = before_window.used_percent;
            let now = now_window.used_percent;
            let act = if now >= 100 && before < 100 {
                mascot::Act::Exhausted
            } else if now >= 90 && before < 90 {
                mascot::Act::Nervous
            } else if now <= 1 && before >= 20 {
                mascot::Act::Fresh
            } else {
                return None;
            };
            Some((provider, act))
        })
}

fn draw_compact_usage(
    gfx: &Gfx,
    content: &VisualCollection,
    geometry: IslandGeometry,
    bar_height: f32,
    providers: &[IslandProvider<'_>],
) -> Result<Vec<(Provider, f32)>> {
    let c = &gfx.compositor;
    let px = |v| geometry.px(v);
    let ink = geometry.ink();
    let scale = geometry.scale;
    let inset = px(13.0);
    let half = (geometry.width - 2.0 * inset) / providers.len().max(1) as f32;
    if half < px(20.0) {
        let icon = gfx.glyph_brush(&[('\u{E9D9}', 1.0)], scale, ink)?;
        add_visual(
            c,
            content,
            &icon.brush.cast()?,
            (geometry.width - icon.width) / 2.0,
            (bar_height - icon.height) / 2.0,
            icon.width,
            icon.height,
        )?;
        let centre = geometry.width / 2.0;
        return Ok(providers
            .iter()
            .map(|(provider, ..)| (*provider, centre))
            .collect());
    }
    let mut anchors = Vec::with_capacity(providers.len());
    for (index, (provider, usage, accent)) in providers.iter().enumerate() {
        anchors.push((*provider, inset + (index as f32 + 0.5) * half));
        // When space is tight the full list is still available in the panel.
        if half < px(20.0) {
            break;
        }
        let icon_size = px(18.0) as u32;
        let start = inset
            + index as f32 * half
            + if half < px(84.0) {
                (half - icon_size as f32) / 2.0
            } else {
                px(21.0)
            };
        if let Some(image) = usage::logo(*provider) {
            let image_brush = gfx.icon_brush(image, icon_size)?;
            let brush: CompositionBrush =
                if !matches!(provider, Provider::Claude | Provider::Gemini) && geometry.light {
                    let tinted = c.CreateMaskBrush()?;
                    tinted.SetMask(&image_brush)?;
                    tinted.SetSource(&c.CreateColorBrushWithColor(rgba(27, 34, 45, 255))?)?;
                    tinted.cast()?
                } else {
                    image_brush.cast()?
                };
            add_visual(
                c,
                content,
                &brush,
                start,
                (bar_height - icon_size as f32) / 2.0,
                icon_size as f32,
                icon_size as f32,
            )?;
        }
        let percent = usage.compact_text();
        if half > px(106.0) {
            let font = if usage.main_window().is_some() {
                14.0
            } else {
                12.0
            };
            let label = gfx.text_brush_sized(&percent, scale, font, true, ink)?;
            let reserve = if usage.main_window().is_some() {
                74.0
            } else {
                50.0
            };
            if label.width <= half - px(reserve) {
                add_visual(
                    c,
                    content,
                    &label.brush.cast()?,
                    start + px(25.0),
                    (bar_height - label.height) / 2.0,
                    label.width,
                    label.height,
                )?;
            }
        }
        if half >= px(84.0) {
            let ring = gfx.usage_ring(
                usage.main_window().map(|window| window.used_percent),
                scale,
                *accent,
            )?;
            add_visual(
                c,
                content,
                &ring.brush.cast()?,
                inset + (index + 1) as f32 * half - px(16.0) - ring.width,
                (bar_height - ring.height) / 2.0,
                ring.width,
                ring.height,
            )?;
        }
    }
    Ok(anchors)
}

fn draw_bubble_usage(
    gfx: &Gfx,
    content: &VisualCollection,
    geometry: IslandGeometry,
    pill_height: f32,
    providers: &[IslandProvider<'_>],
) -> Result<Vec<(Provider, f32)>> {
    let c = &gfx.compositor;
    let px = |v| geometry.px(v);
    let ink = geometry.ink();
    let scale = geometry.scale;
    let inset = px(8.0);
    let slot = (geometry.width - 2.0 * inset) / providers.len().max(1) as f32;
    if slot < px(20.0) {
        let icon = gfx.glyph_brush(&[('\u{E9D9}', 1.0)], scale, ink)?;
        add_visual(
            c,
            content,
            &icon.brush.cast()?,
            (geometry.width - icon.width) / 2.0,
            (pill_height - icon.height) / 2.0,
            icon.width,
            icon.height,
        )?;
        let centre = geometry.width / 2.0;
        return Ok(providers
            .iter()
            .map(|(provider, ..)| (*provider, centre))
            .collect());
    }
    let icon_size = px(15.0) as u32;
    let gap = px(4.0);
    let mut anchors = Vec::with_capacity(providers.len());
    for (index, (provider, usage, _accent)) in providers.iter().enumerate() {
        let slot_left = inset + index as f32 * slot;
        anchors.push((*provider, slot_left + slot / 2.0));
        let percent = usage.compact_text();
        let label = if slot >= px(44.0) {
            let label = gfx.text_brush_sized(&percent, scale, 11.5, true, ink)?;
            (label.width + icon_size as f32 + gap <= slot).then_some(label)
        } else {
            None
        };
        let group_width = icon_size as f32 + label.as_ref().map_or(0.0, |text| gap + text.width);
        let start = slot_left + ((slot - group_width) / 2.0).max(0.0);
        if let Some(image) = usage::logo(*provider) {
            let image_brush = gfx.icon_brush(image, icon_size)?;
            let brush: CompositionBrush =
                if !matches!(provider, Provider::Claude | Provider::Gemini) && geometry.light {
                    let tinted = c.CreateMaskBrush()?;
                    tinted.SetMask(&image_brush)?;
                    tinted.SetSource(&c.CreateColorBrushWithColor(rgba(27, 34, 45, 255))?)?;
                    tinted.cast()?
                } else {
                    image_brush.cast()?
                };
            add_visual(
                c,
                content,
                &brush,
                start,
                (pill_height - icon_size as f32) / 2.0,
                icon_size as f32,
                icon_size as f32,
            )?;
        }
        if let Some(label) = label {
            add_visual(
                c,
                content,
                &label.brush.cast()?,
                start + icon_size as f32 + gap,
                (pill_height - label.height) / 2.0,
                label.width,
                label.height,
            )?;
        }
    }
    Ok(anchors)
}

fn track_title(track: &Track) -> &str {
    if track.title.trim().is_empty() {
        strings::text().media_title
    } else {
        &track.title
    }
}

fn draw_compact_player(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    width: f32,
    height: f32,
    track: &Track,
    cover: Option<&CompositionSurfaceBrush>,
) -> Result<()> {
    let c = &gfx.compositor;
    let px = |v| geometry.px(v);
    let ink = geometry.ink();
    let side = px(18.0).min(height).min(width);
    let x = px(23.0) + side;
    let show_title = width > x + px(18.0);
    let note_x = if show_title {
        px(18.0)
    } else {
        (width - side) / 2.0
    };
    if let Some(cover) = cover {
        let visual = add_visual(
            c,
            layers,
            &cover.cast()?,
            note_x,
            (height - side) / 2.0,
            side,
            side,
        )?;
        visual.SetOpacity(if track.playing { 1.0 } else { 0.7 })?;
        // The artwork is square; in the bar it shows as a circle.
        let round = c.CreateRoundedRectangleGeometry()?;
        round.SetSize(Vector2::new(side, side))?;
        round.SetCornerRadius(Vector2::new(side / 2.0, side / 2.0))?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
    }
    if show_title {
        let label = gfx.text_brush_fitted(
            track_title(track),
            geometry.scale,
            11.5,
            true,
            ink,
            width - x - px(13.0),
        )?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x,
            (height - label.height) / 2.0,
            label.width,
            label.height,
        )?;
    }
    Ok(())
}

struct BubbleMusic {
    artwork_size: f32,
    label: LabelBrush,
    width: f32,
}

fn prepare_bubble_music(gfx: &Gfx, look: &Look, track: &Track) -> Result<BubbleMusic> {
    let px = |v: f32| (v * look.scale).round();
    let ink = if look.light { Ink::Dark } else { Ink::Light };
    let artwork_size = px(18.0);
    let left_pad = px(10.0);
    let gap = px(6.0);
    let right_pad = px(8.0);
    let max_text =
        (px(BUBBLE_MUSIC_WIDTH) - left_pad - artwork_size - gap - right_pad).max(px(18.0));
    let label = gfx.text_brush_fitted(track_title(track), look.scale, 11.5, true, ink, max_text)?;
    let width = (left_pad + artwork_size + gap + label.width + right_pad)
        .min(px(BUBBLE_MUSIC_WIDTH))
        .ceil();
    Ok(BubbleMusic {
        artwork_size,
        label,
        width,
    })
}

fn draw_bubble_player(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    height: f32,
    track: &Track,
    prepared: &BubbleMusic,
    cover: Option<&CompositionSurfaceBrush>,
) -> Result<()> {
    let width = geometry.width;
    let c = &gfx.compositor;
    let px = |v| geometry.px(v);
    let ink = geometry.ink();
    let side = prepared.artwork_size.min(height).min(width);
    let left_pad = px(10.0);
    let gap = px(6.0);
    let right_pad = px(8.0);
    let text_x = left_pad + side + gap;
    let max_label_width = width - text_x - right_pad;
    let show_title = max_label_width >= px(18.0);
    let note_x = if show_title {
        left_pad
    } else {
        (width - side) / 2.0
    };
    if let Some(cover) = cover {
        let visual = add_visual(
            c,
            layers,
            &cover.cast()?,
            note_x,
            (height - side) / 2.0,
            side,
            side,
        )?;
        visual.SetOpacity(if track.playing { 1.0 } else { 0.7 })?;
        // The artwork is square; in the bar it shows as a circle.
        let round = c.CreateRoundedRectangleGeometry()?;
        round.SetSize(Vector2::new(side, side))?;
        round.SetCornerRadius(Vector2::new(side / 2.0, side / 2.0))?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
    }
    if show_title {
        let fitted;
        let label = if prepared.label.width <= max_label_width {
            &prepared.label
        } else {
            fitted = gfx.text_brush_fitted(
                track_title(track),
                geometry.scale,
                11.5,
                true,
                ink,
                max_label_width,
            )?;
            &fitted
        };
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            text_x,
            (height - label.height) / 2.0,
            label.width,
            label.height,
        )?;
    }
    Ok(())
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        self.tray_registry = None;
        self.tray = None;
        self.keyboard = None;
        self.cancel_progress();
        self.search_watch = None;
        self.settings_watch = None;
        self.privacy_watch = None;
        self.bluetooth = None;
        self.accessories = None;
        self.exit_animation = None;
        self.media = None;
        let _ = ISLAND_HOOK_WINDOW.compare_exchange(
            self.hwnd.0 as isize,
            0,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        set_hit_zones(self.hwnd.0 as isize, None);
        edge_watch::set_menu_bar(self.hwnd, None);
        if let Some(hook) = self.outside_click_hook.take() {
            // SAFETY: Do not leave a callback pointing at a destroyed window.
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
        // Give the reserved strip back before the window goes away.
        self.appbar = None;
        // SAFETY: Our own window, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod island_tests {
    use super::*;

    #[test]
    #[ignore = "Hidden compositor fixture; reads current tray icons without invoking them"]
    fn native_tray_icons_build_their_own_click_zones() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, false, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let start = Instant::now();
        while bar
            .tray
            .as_ref()
            .is_none_or(|t| t.snapshot().icons().is_empty())
            && start.elapsed() < Duration::from_secs(8)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let snapshot = bar.tray.as_ref().context("tray worker")?.snapshot();
        anyhow::ensure!(
            !snapshot.icons().is_empty(),
            "no Windows-visible tray icons on this desktop"
        );
        let mut look = bar.look.clone().context("initial menu bar look")?;
        look.tray = snapshot.clone();
        for light in [false, true] {
            look.light = light;
            bar.apply_look(&gfx, look.clone())?;
            for icon in snapshot.icons() {
                let zones: Vec<_> = bar
                    .zones
                    .iter()
                    .filter(|(_, _, a)| *a == Action::TrayIcon(icon.id))
                    .collect();
                assert_eq!(zones.len(), 1);
                assert!(zones[0].1 > zones[0].0);
            }
            assert!(bar.zones.iter().any(|(_, _, a)| *a == Action::HiddenIcons));
            assert!(!bar.visible);
        }
        Ok(())
    }

    #[test]
    fn each_bar_keeps_its_own_popup_clicks() {
        let laptop = HitZones {
            bar_top: 0,
            bar_bottom: 35,
            triggers: (700, 1200),
            panel: (650, 1250),
            panel_bottom: 400,
            speaker: (0, 0),
            timer: (1300, 1470),
        };
        let monitor = HitZones {
            bar_top: 0,
            bar_bottom: 28,
            triggers: (2650, 3050),
            panel: (2600, 3100),
            panel_bottom: 330,
            speaker: (3600, 3620),
            timer: (0, 0),
        };
        set_hit_zones(1, Some(laptop));
        set_hit_zones(2, Some(monitor));
        let at = |x, y| POINT { x, y };
        // In each bar's island, popup, speaker or timer; not in the other's.
        assert!(hit_zones(1).keeps(at(900, 10)));
        assert!(hit_zones(1).keeps(at(900, 200)));
        assert!(hit_zones(1).keeps(at(1400, 10)) && !hit_zones(1).keeps(at(1400, 40)));
        assert!(!hit_zones(1).keeps(at(2800, 10)));
        assert!(hit_zones(2).keeps(at(2800, 200)));
        assert!(hit_zones(2).keeps(at(3610, 10)));
        assert!(!hit_zones(2).keeps(at(2800, 340)));
        // Below a bar and beside its popup, the pointer goes through.
        assert!(hit_zones(2).passes(2000, 30));
        assert!(!hit_zones(2).passes(2800, 30));
        assert!(!hit_zones(1).passes(500, 30));
        set_hit_zones(2, None);
        assert!(!hit_zones(2).keeps(at(2800, 10)));
        set_hit_zones(1, None);
    }

    #[test]
    fn progress_coordinates_clamp_outside_the_track_and_ignore_invalid_input() {
        let span = Span {
            left: 20.0,
            right: 220.0,
        };
        assert_eq!(span.fraction(20.0), Some(0.0));
        assert_eq!(span.fraction(120.0), Some(0.5));
        assert_eq!(span.fraction(220.0), Some(1.0));
        assert_eq!(span.fraction(-100.0), Some(0.0));
        assert_eq!(span.fraction(500.0), Some(1.0));
        assert_eq!(span.fraction(f32::NAN), None);
        assert_eq!(Span::default().fraction(0.0), None);
    }

    #[test]
    fn accepted_seek_keeps_its_preview_until_the_player_updates_its_timeline() {
        let track = Track::test_fixture();
        let gesture = SeekGesture {
            span: Span {
                left: 0.0,
                right: 100.0,
            },
            track: track.clone(),
            fraction: 0.8,
            pending: None,
        };
        assert!(!gesture.settled(Some(&track), None, Instant::now()));
        assert!(!gesture.settled(Some(&track), Some(true), Instant::now()));
        assert!(gesture.settled(Some(&track), Some(false), Instant::now()));
        let mut confirmed = track;
        confirmed.timeline = confirmed.timeline.map(|timeline| timeline.preview(0.8));
        assert!(gesture.settled(Some(&confirmed), Some(true), Instant::now()));
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic media, no player commands or capture"]
    fn native_progress_gesture_previews_commits_and_cancels_without_player_io() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.audio = None;
        let track = Track::test_fixture();
        bar.media = Some(media::Watch::test_snapshot(track.clone()));
        let mut look = bar.look.clone().context("look")?;
        look.panel = Some(Island::Music);
        look.track = Some(track.clone());
        bar.build(&gfx, &look)?;
        bar.look = Some(look);
        bar.panel = Some(Island::Music);
        let span = bar
            .island_hits
            .iter()
            .find_map(|hit| match hit.action {
                IslandAction::Seek(span) => Some(span),
                _ => None,
            })
            .context("seek hit area")?;
        // Inject only test state; never capture the user's mouse or contact a player.
        bar.seek_gesture = Some(SeekGesture {
            span,
            track: track.clone(),
            fraction: 0.0,
            pending: None,
        });
        bar.move_progress(span.left + span.width() / 2.0);
        bar.progress_tick(&gfx)?;
        assert_eq!(
            bar.progress_controls
                .as_ref()
                .context("progress")?
                .elapsed_seconds,
            Some(120)
        );
        assert!(bar.release_progress(Some(span.right)));
        assert!(
            bar.seek_gesture
                .as_ref()
                .is_some_and(|gesture| gesture.pending.is_some())
        );
        bar.progress_tick(&gfx)?;
        assert_eq!(
            bar.progress_controls
                .as_ref()
                .context("progress")?
                .elapsed_seconds,
            Some(240)
        );
        // A pending result cannot leave a stuck preview, including on pause/rejection.
        if let Some(gesture) = &mut bar.seek_gesture {
            gesture.pending = Some((1, Instant::now()));
        }
        bar.progress_tick(&gfx)?;
        assert!(bar.seek_gesture.is_none());
        bar.seek_gesture = Some(SeekGesture {
            span,
            track,
            fraction: 0.7,
            pending: None,
        });
        assert!(bar.release_progress(None)); // Lost capture / Escape never commits.
        assert!(bar.seek_gesture.is_none());
        assert!(bar.release_progress(Some(span.left))); // Consume late mouse-up.
        assert!(!bar.release_progress(Some(span.left)));
        bar.set_visible(false)?;
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic preferences, no Windows settings writes"]
    fn native_status_items_follow_windows_preferences_without_overrides() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        look.battery = Some(Battery {
            percent: 75,
            charging: false,
            saver: false,
        });
        look.accessories = [None, None];
        look.status.bluetooth_on = false;
        let mut battery_width = [0.0; 2];
        for mask in 0..16 {
            look.status.buttons = TaskbarButtons {
                search: mask & 1 != 0,
                task_view: mask & 2 != 0,
                widgets: mask & 4 != 0,
            };
            look.status.battery_percentage = mask & 8 != 0;
            bar.apply_look(&gfx, look.clone())?;
            for (action, on) in [
                (Action::Search, look.status.buttons.search),
                (Action::TaskView, look.status.buttons.task_view),
                (Action::Widgets, look.status.buttons.widgets),
            ] {
                assert_eq!(
                    bar.zones.iter().filter(|(_, _, a)| *a == action).count(),
                    usize::from(on)
                );
            }
            // The battery is the one Power zone. Its percentage must add
            // label width, without introducing another clickable control.
            let mut power = bar.zones.iter().filter(|(_, _, a)| *a == Action::Power);
            let battery = power.next().context("battery zone")?;
            assert!(power.next().is_none());
            battery_width[usize::from(look.status.battery_percentage)] = battery.1 - battery.0;
        }
        assert!(battery_width[1] > battery_width[0]);
        // No phantom battery or percentage on a desktop without a battery.
        look.battery = None;
        bar.apply_look(&gfx, look)?;
        let count = |action: Action| bar.zones.iter().filter(|(_, _, a)| *a == action).count();
        // Only the control center opens all of quick settings; the network
        // icon has its own list (issue #55).
        assert_eq!(count(Action::QuickSettings), 1);
        assert_eq!(count(Action::Network), 1);
        assert_eq!(count(Action::Power), 0);

        // The native registry handler reads the real Windows values without
        // replacing the media/provider snapshot or resetting the clock timer.
        bar.registry_changed(&gfx)?;
        let current = bar.look.as_ref().context("updated look")?;
        assert!(current.status.buttons == status::taskbar_buttons());
        assert_eq!(
            current.status.battery_percentage,
            status::battery_percentage_enabled()
        );
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; keeps the computer awake for a moment"]
    fn native_caffeine_button_switches_every_bar_and_says_so_under_the_pointer() -> Result<()> {
        use anyhow::Context;
        let (_queue, gfx) = crate::gfx::lock_clock::private_gfx()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let screen = bar.look.as_ref().context("initial look")?.screen;
        // Any display does: the copy is hidden too.
        bar.set_displays(&gfx, &[screen])?;
        let place = |bar: &MenuBar| {
            bar.zones
                .iter()
                .position(|(_, _, action)| *action == Action::Caffeine)
        };
        let index = place(&bar).context("caffeine zone")?;
        let (left, right, _) = bar.zones[index];
        let control_center = bar
            .zones
            .iter()
            .position(|(_, _, action)| *action == Action::QuickSettings)
            .context("control center zone")?;
        assert_eq!(index, bar.zones.len() - 2, "only the timer is further left");
        assert!(index > control_center && right <= bar.zones[control_center].0);
        let (x, y) = ((left + right) / 2.0, 10.0);
        let bar_height = bar.visual_height;

        bar.hover_tip(&gfx, x, y)?;
        assert!(bar.tip.is_some() && bar.visual_height > bar_height);
        for on in [true, false] {
            bar.click(&gfx, x, y)?;
            assert_eq!(caffeine::is_on(), on);
            for bar in std::iter::once(&bar).chain(&bar.mirrors) {
                assert_eq!(bar.look.as_ref().map(|look| look.awake), Some(on));
            }
            assert!(bar.tip.is_some() && bar.visual_height > bar_height);
        }
        // Its menu takes the place of the words.
        assert!(bar.caffeine_menu_anchor(&gfx, left - 200.0, y)?.is_none());
        assert!(bar.tip.is_some());
        let anchor = bar.caffeine_menu_anchor(&gfx, x, y)?.context("menu")?;
        assert!(anchor.y >= bar.bounds.bottom);
        assert!(bar.tip.is_none() && bar.visual_height == bar_height);
        bar.hover_tip(&gfx, x, y)?;
        bar.hover_tip(&gfx, left - 200.0, y)?;
        assert!(bar.tip.is_none() && bar.visual_height == bar_height);

        // From the copy on the other display.
        let copy = bar.mirrors[0].hwnd.0 as isize;
        for on in [true, false] {
            bar.with_bar(&gfx, copy, |bar| bar.click(&gfx, x, y))?;
            assert_eq!(caffeine::is_on(), on);
            for bar in std::iter::once(&bar).chain(&bar.mirrors) {
                assert_eq!(bar.look.as_ref().map(|look| look.awake), Some(on));
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic preferences, nothing is opened"]
    fn native_control_center_opens_under_its_icon_on_every_bar() -> Result<()> {
        use anyhow::Context;
        let (_queue, gfx) = crate::gfx::lock_clock::private_gfx()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let screen = bar.look.as_ref().context("initial look")?.screen;
        bar.set_displays(&gfx, &[screen])?;
        let copy = bar.mirrors[0].hwnd.0 as isize;
        let check = |bar: &mut MenuBar| -> Result<()> {
            let on = |wanted| {
                bar.zones
                    .iter()
                    .find(move |(_, _, action)| *action == wanted)
            };
            let (left, right, _) = *on(Action::QuickSettings).context("its zone")?;
            let (beside, _, _) = *on(Action::Caffeine).context("caffeine zone")?;
            let middle = (left + right) / 2.0;
            let height = (bar.bounds.bottom - bar.bounds.top) as f32;

            // A press must leave the keyboard to the panel: it would close,
            // and the click then open it again.
            use windows::Win32::UI::WindowsAndMessaging::{HTCLIENT, SendMessageW};
            let press = LPARAM(((WM_LBUTTONDOWN << 16) | HTCLIENT) as isize);
            let window = WPARAM(bar.hwnd.0 as usize);
            // SAFETY: A message to our own hidden window.
            let answer =
                unsafe { SendMessageW(bar.hwnd, WM_MOUSEACTIVATE, Some(window), Some(press)) };
            assert_eq!(answer.0, MA_NOACTIVATE as isize);

            // A notice of the bar's own makes room for the panel.
            bar.hover_tip(&gfx, beside + 1.0, 10.0)?;
            assert!(bar.tip.is_some());
            let anchor = bar.control_center_anchor(&gfx, middle, 10.0)?;
            let anchor = anchor.context("on its icon")?;
            assert!(bar.tip.is_none());
            assert_eq!(anchor.y, bar.bounds.bottom, "right under the bar");
            assert_eq!(anchor.x, bar.bounds.left + middle as i32);

            for (x, y) in [(beside + 1.0, 10.0), (middle, height + 1.0), (middle, -1.0)] {
                let anchor = bar.control_center_anchor(&gfx, x, y)?;
                assert!(anchor.is_none(), "not at {x}, {y}");
            }
            Ok(())
        };
        check(&mut bar)?;
        bar.with_bar(&gfx, copy, check)?;
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic preferences, nothing is opened"]
    fn native_notification_bell_takes_the_right_end_only_when_chosen() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        for notifications in [false, true, false] {
            look.widgets.notifications = notifications;
            bar.apply_look(&gfx, look.clone())?;
            // Zones are pushed from the right edge inward.
            let order: Vec<Action> = bar.zones.iter().map(|(_, _, a)| *a).collect();
            let expected: &[Action] = if notifications {
                &[Action::Notifications, Action::Clock, Action::QuickSettings]
            } else {
                &[Action::Clock, Action::QuickSettings]
            };
            assert_eq!(order.get(..expected.len()), Some(expected));
            assert_eq!(
                order
                    .iter()
                    .filter(|a| **a == Action::Notifications)
                    .count(),
                usize::from(notifications)
            );
        }
        // The clock target is not drawn: choosing one keeps the same look.
        let drawn = bar.look.clone();
        bar.set_clock_target(Some("ms-clock:"));
        assert_eq!(bar.clock_target.as_deref(), Some("ms-clock:"));
        assert!(bar.look == drawn);
        bar.set_clock_target(None);
        assert_eq!(bar.clock_target, None);
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic network states"]
    fn native_network_moments_wait_out_brief_drops_and_tell_once() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, false, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.cue = None;
        bar.online = None;
        let act = |bar: &mut MenuBar| bar.cue.take().map(|(act, _)| act);
        // The first reading is only the starting point.
        bar.status.network = Network::Ethernet;
        bar.watch_network();
        assert_eq!(act(&mut bar), None);
        // A brief drop says nothing.
        bar.status.network = Network::Offline;
        bar.watch_network();
        assert_eq!(act(&mut bar), None);
        bar.status.network = Network::Ethernet;
        bar.watch_network();
        assert_eq!(act(&mut bar), None);
        // Down for the grace period: told once.
        bar.status.network = Network::Offline;
        bar.watch_network();
        bar.offline_since = Some(Instant::now() - OFFLINE_GRACE);
        bar.watch_network();
        assert_eq!(act(&mut bar), Some(mascot::Act::Offline));
        bar.watch_network();
        assert_eq!(act(&mut bar), None);
        // Back: relief, also once.
        bar.status.network = Network::Ethernet;
        bar.watch_network();
        assert_eq!(act(&mut bar), Some(mascot::Act::Online));
        bar.watch_network();
        assert_eq!(act(&mut bar), None);
        // A hidden bar hands the moment over without a point (the dock's).
        bar.cue = Some((mascot::Act::Online, 10));
        assert!(bar.take_cue().is_some_and(|(_, point)| point.is_none()));
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic coverage changes"]
    fn native_intelligent_bar_hides_only_while_covered_and_reserves_nothing() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, false, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.set_visible(true)?;
        assert!(bar.reserved_strip().is_some());
        bar.set_smart_hide(true)?;
        // Intelligent: shown, but maximized windows get the whole screen.
        assert!(!bar.auto_hide && bar.reserved_strip().is_none());
        bar.set_covered(&gfx, true)?;
        assert!(bar.auto_hide);
        bar.set_covered(&gfx, false)?;
        assert!(!bar.auto_hide && !bar.revealed && bar.hide_until.is_none());
        // Automatically hide wins: coverage changes nothing.
        bar.set_auto_hide(true)?;
        bar.set_covered(&gfx, true)?;
        assert!(bar.auto_hide);
        bar.set_covered(&gfx, false)?;
        assert!(bar.auto_hide);
        // Back to intelligent while covered: hidden at once.
        bar.set_covered(&gfx, true)?;
        bar.set_auto_hide(false)?;
        assert!(bar.auto_hide);
        // Always visible: reserves its strip again and shows.
        bar.set_smart_hide(false)?;
        assert!(!bar.auto_hide && bar.reserved_strip().is_some());
        bar.set_visible(false)?;
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic monitor readings"]
    fn native_system_monitor_sits_beside_the_app_name_and_samples_only_while_shown() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let widgets = MenuBarWidgets {
            system_monitor: true,
            ..MenuBarWidgets::default()
        };
        let mut bar = MenuBar::create(&gfx, false, false, false, widgets)?;
        bar.set_visible(false)?;
        // Hidden, nothing is sampled.
        assert!(bar.monitor.is_none());
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        look.scale = 1.0;
        look.app_name = "Explorador de Windows".into();
        let title = gfx.text_brush_fitted(
            &look.app_name,
            look.scale,
            13.0,
            true,
            if look.light { Ink::Dark } else { Ink::Light },
            220.0_f32.min(1920.0 * 0.22),
        )?;
        let app_name_end = SIDE_MARGIN + title.width;
        let lines = |cpu: &str, down: &str| {
            [
                format!("CPU {cpu}"),
                "RAM 48%".to_owned(),
                "↑ 12 KB/s".to_owned(),
                format!("↓ {down}"),
            ]
        };
        let zone = |bar: &MenuBar| {
            bar.zones
                .iter()
                .find(|(_, _, action)| *action == Action::SystemMonitor)
                .map(|(left, right, _)| (*left, *right))
        };
        look.monitor = None;
        bar.apply_look(&gfx, look.clone())?;
        assert_eq!(zone(&bar), None);
        look.monitor = Some(lines("5%", "0 KB/s"));
        bar.apply_look(&gfx, look.clone())?;
        let narrow = zone(&bar).context("monitor zone")?;
        assert!(narrow.0 > app_name_end);
        assert!(narrow.1 < 1920.0 / 2.0);
        look.monitor = Some(lines("100%", "35,5 MB/s"));
        bar.apply_look(&gfx, look.clone())?;
        let wide = zone(&bar).context("monitor zone")?;
        assert!(wide.0 == narrow.0 && wide.1 > narrow.1);
        // Narrower digits again: the columns keep their widest size, so the
        // app title and island do not shift back and forth.
        look.monitor = Some(lines("5%", "0 KB/s"));
        bar.apply_look(&gfx, look)?;
        assert_eq!(zone(&bar), Some(wide));
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic volume, no audio writes"]
    fn native_volume_slider_hangs_under_the_speaker_while_there_is_an_output() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        // SAFETY: All composition objects stay on this test's STA thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.audio = None;
        let volume = Volume {
            muted: false,
            level: 2,
            percent: 40,
        };
        bar.status.volume = Some(volume);
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        look.track = None;
        look.status.volume = Some(volume);
        look.panel = Some(Island::Volume);
        bar.apply_look(&gfx, look.clone())?;
        assert_eq!(bar.panel, Some(Island::Volume));
        let (speaker_left, speaker_right, _) = *bar
            .zones
            .iter()
            .find(|(_, _, action)| *action == Action::Sound)
            .context("speaker zone")?;
        // The capsule hangs centred under the speaker, with its slider and mute.
        let center = (bar.panel_span.left + bar.panel_span.right) / 2.0;
        assert!(bar.panel_span.width() > 0.0);
        assert!(center > speaker_left && center < speaker_right);
        assert!(
            bar.island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Volume(_)))
        );
        assert!(
            bar.island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Mute))
        );
        assert!(bar.volume_controls.is_some());
        // The wheel anywhere on the pill: 5 % a notch, 1 % with Shift.
        let (left, top, right, bottom) = bar.volume_area.context("the pill")?;
        let at = |x: f32, y: f32| POINT {
            x: bar.bounds.left + x as i32,
            y: bar.bounds.top + y as i32,
        };
        let middle = (left + right) / 2.0;
        let (upper, lower) = (at(middle, top + 3.0), at(middle, bottom - 3.0));
        let (beside, below) = (at(left - 3.0, top + 3.0), at(middle, bottom + 3.0));
        for (point, delta, fine, expected) in [
            (upper, 120, false, 45),
            (lower, 120, true, 46),
            (lower, -120, false, 41),
            (upper, -120, true, 40),
            (upper, 2400, false, 100),
            (upper, 120, false, 100),
            (upper, -120, true, 99),
            (upper, -12000, false, 0),
        ] {
            assert!(bar.scroll_island_at(&gfx, point, delta, fine)?);
            assert_eq!(bar.pending_volume, Some(expected));
            let controls = bar.volume_controls.as_ref().context("slider")?;
            assert_eq!(controls.label_percent, expected);
            assert_eq!(controls.position_percent, Some(expected));
        }
        bar.flush_volume()?;
        assert!(bar.pending_volume.is_none() && bar.volume_target.is_none());
        for point in [beside, below] {
            assert!(!bar.scroll_island_at(&gfx, point, 120, false)?);
        }
        assert!(bar.pending_volume.is_none());
        // Without an output there is nothing to slide: the panel closes.
        look.status.volume = None;
        bar.apply_look(&gfx, look.clone())?;
        assert_eq!(bar.panel, None);
        assert_eq!(bar.panel_span.width(), 0.0);

        // Through a real click on the speaker: it opens, a second one closes.
        // Clicks redraw from the real screen, so lay the bar out from it too.
        bar.status.volume = Some(volume);
        bar.refresh(&gfx)?;
        let (left, right, _) = *bar
            .zones
            .iter()
            .find(|(_, _, action)| *action == Action::Sound)
            .context("speaker zone")?;
        let x = (left + right) / 2.0;
        bar.click(&gfx, x, 10.0)?;
        assert_eq!(bar.panel, Some(Island::Volume));
        assert!(bar.panel_span.width() > 0.0);
        // Windows follows a click with a move: resting on the speaker, or
        // going down to the slider, keeps it open.
        bar.pointer_moved(&gfx, x, 10.0)?;
        let below = (bar.bounds.bottom - bar.bounds.top) as f32 + 4.0;
        bar.pointer_moved(&gfx, x, below)?;
        assert_eq!(bar.panel, Some(Island::Volume));
        bar.click(&gfx, x, 10.0)?;
        assert_eq!(bar.panel, None);
        // Moving away along the bar closes it, as the island's panels close.
        bar.click(&gfx, x, 10.0)?;
        assert_eq!(bar.panel, Some(Island::Volume));
        bar.pointer_moved(&gfx, (x - 300.0).max(0.0), 10.0)?;
        assert_eq!(bar.panel, None);
        Ok(())
    }

    #[test]
    #[ignore = "Hidden compositor fixture; synthetic Bluetooth states, no hardware changes"]
    fn native_bluetooth_indicator_appears_only_for_an_enabled_system_radio() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.bluetooth = None;
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        for on in [false, true, false] {
            look.status.bluetooth_on = on;
            bar.status.bluetooth_on = on;
            bar.apply_look(&gfx, look.clone())?;
            assert_eq!(
                bar.zones
                    .iter()
                    .filter(|(_, _, action)| *action == Action::Bluetooth)
                    .count(),
                usize::from(on)
            );
        }
        // The native event handler updates the cached Look instead of running
        // provider/process scans or re-reading unrelated Windows preferences.
        look.status.bluetooth_on = true;
        bar.apply_look(&gfx, look)?;
        bar.bluetooth_changed(&gfx)?;
        assert!(
            !bar.zones
                .iter()
                .any(|(_, _, action)| *action == Action::Bluetooth)
        );
        Ok(())
    }

    #[test]
    #[ignore = "Native popup layout/input regression; hidden window, no audio writes"]
    fn native_popup_overflow_and_layout_changes_keep_input_in_sync() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        // SAFETY: All composition objects stay on this test's STA thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.audio = None;
        let mut look = bar.look.clone().context("initial look")?;
        look.screen = RECT {
            left: -1920,
            top: -768,
            right: 0,
            bottom: 0,
        };
        look.track = None;
        look.panel = Some(Island::Usage);
        look.usage_enabled = true;
        look.active_providers.0.fill(true);
        for provider in Provider::ALL {
            look.usage.providers[provider as usize] = ProviderUsage {
                state: State::Ready,
                windows: [300, 10_080]
                    .into_iter()
                    .map(|minutes| usage::Window {
                        label: None,
                        minutes,
                        used_percent: 30,
                        resets_at: None,
                    })
                    .collect(),
                fetched_at: Some(std::time::SystemTime::now()),
            };
        }
        let opencode = &mut look.usage.providers[Provider::OpenCode as usize];
        opencode.windows.push(usage::Window {
            label: None,
            minutes: 43_200,
            used_percent: 10,
            resets_at: None,
        });
        for style in [IslandStyle::Notch, IslandStyle::Bubble] {
            look.widgets.island_style = style;
            for scale in [1.0, 1.5, 2.0] {
                look.scale = scale;
                for light in [false, true] {
                    look.light = light;
                    bar.usage_scroll = 0.0;
                    bar.build(&gfx, &look)?;
                    assert!(bar.visual_height <= 769, "popup must fit a 768 px display");
                    if scale == 1.0 {
                        assert!(bar.usage_viewport.is_none());
                        continue;
                    }
                    let viewport = bar
                        .usage_viewport
                        .as_ref()
                        .context("overflow needs a viewport")?;
                    let bounds = viewport.bounds;
                    let maximum = viewport.maximum;
                    assert!(maximum > 0.0);
                    let body = viewport.content.clone();
                    let down = viewport.down.clone();
                    let root = bar.surface.Children()?.First()?.Current()?;
                    for _ in 0..20 {
                        assert!(bar.scroll_usage(48.0)?);
                    }
                    assert_eq!(bar.surface.Children()?.First()?.Current()?, root);
                    assert_eq!(bar.usage_scroll, maximum);
                    assert_eq!(body.Offset()?.Y, -(maximum * scale).round());
                    assert_eq!(down.Opacity()?, 0.22);
                    let up = bar
                        .island_hits
                        .iter()
                        .find(|hit| matches!(hit.action, IslandAction::ScrollUsage(-1)))
                        .context("scroll up button")?;
                    let (left, top, right, bottom) = up.bounds;
                    assert!(
                        left >= bounds.0
                            && top >= bounds.1
                            && right <= bounds.2
                            && bottom <= bounds.3
                    );
                    bar.click(&gfx, (left + right) / 2.0, (top + bottom) / 2.0)?;
                    assert!(bar.usage_scroll < maximum);
                    assert_eq!(bar.surface.Children()?.First()?.Current()?, root);
                    assert!(bar.scroll_usage(-10_000.0)?);
                    assert_eq!(bar.usage_scroll, 0.0);
                }
            }
        }
        // A busy refresh is not another active input target.
        look.usage_refreshing = true;
        bar.build(&gfx, &look)?;
        assert!(
            !bar.island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Refresh))
        );
        look.usage_refreshing = false;
        bar.scroll_usage(10_000.0)?;
        look.active_providers.0.fill(false);
        look.active_providers.0[Provider::Codex as usize] = true;
        bar.build(&gfx, &look)?;
        assert_eq!(bar.usage_scroll, 0.0); // A refresh that removes rows clamps the offset.
        assert!(bar.usage_viewport.is_none());

        look.panel = Some(Island::Music);
        look.track = Some(Track::test_fixture());
        bar.panel = look.panel;
        bar.status.volume = Some(Volume {
            level: 2,
            muted: false,
            percent: 50,
        });
        look.status = bar.status;
        bar.apply_look(&gfx, look.clone())?;
        bar.apply_volume_reading(
            &gfx,
            Some(Volume {
                level: 0,
                muted: true,
                percent: 0,
            }),
        )?;
        // Mute/glyph changes render the current snapshot; a full refresh would
        // replace this monitor and scan live processes/system status again.
        assert!(
            bar.look
                .as_ref()
                .is_some_and(|current| current.screen == look.screen
                    && current.status.volume.is_some_and(|volume| volume.muted))
        );
        let span = bar
            .island_hits
            .iter()
            .find_map(|hit| match hit.action {
                IslandAction::Volume(span) => Some(span),
                _ => None,
            })
            .context("slider")?;
        bar.volume_drag = Some(span); // Never capture the user's mouse in a test.
        bar.queue_volume(span, span.top);
        look.scale = 1.5;
        bar.apply_look(&gfx, look.clone())?;
        assert!(
            bar.volume_drag.is_none()
                && bar.pending_volume.is_none()
                && bar.volume_target.is_none()
        );
        assert!(bar.release_volume(Some(span.bottom))?); // Late up must not activate another button.
        let span = bar
            .island_hits
            .iter()
            .find_map(|hit| match hit.action {
                IslandAction::Volume(span) => Some(span),
                _ => None,
            })
            .context("new slider")?;
        bar.volume_drag = Some(span);
        bar.queue_volume(span, span.bottom);
        // Move the capsule by changing its anchor style, without changing the
        // monitor/DPI. A provider count can now leave the capsule in place.
        look.widgets.island_style = IslandStyle::Notch;
        bar.apply_look(&gfx, look.clone())?;
        assert!(bar.volume_drag.is_none() && bar.pending_volume.is_none());

        // A trigger that cannot fit must not leave a latent open popup.
        look.screen.right = look.screen.left + 160;
        bar.apply_look(&gfx, look.clone())?;
        assert!(bar.panel.is_none() && bar.look.as_ref().is_some_and(|look| look.panel.is_none()));
        let mut wide = bar.look.clone().context("crowded look")?;
        wide.screen.right = wide.screen.left + 1920;
        bar.apply_look(&gfx, wide)?;
        assert!(bar.panel_span.width() <= 0.0 && bar.usage_viewport.is_none());
        Ok(())
    }

    #[test]
    fn full_black_is_pure_black_and_only_for_the_dark_notch() {
        for glass in [false, true] {
            assert_eq!(island_fill(false, glass, true), rgba(0, 0, 0, 255));
            assert_ne!(island_fill(false, glass, false), rgba(0, 0, 0, 255));
            assert_eq!(
                island_fill(true, glass, true),
                island_fill(true, glass, false)
            );
        }
    }

    #[test]
    fn the_wheel_changes_the_volume_by_whole_percents_and_keeps_the_rest() {
        let mut rest = 0;
        assert_eq!(wheel_percent(&mut rest, 120, VOLUME_STEP), 5);
        assert_eq!(wheel_percent(&mut rest, -240, VOLUME_STEP), -10);
        assert_eq!(wheel_percent(&mut rest, 120, VOLUME_FINE_STEP), 1);
        assert_eq!(rest, 0);
        // A touchpad's small steps add up to the same.
        let turned: i32 = (0..12)
            .map(|_| wheel_percent(&mut rest, 10, VOLUME_STEP))
            .sum();
        assert_eq!((turned, rest), (5, 0));
        // Turning back answers at once, without undoing the rest first.
        assert_eq!(wheel_percent(&mut rest, 100, VOLUME_FINE_STEP), 0);
        assert_eq!(wheel_percent(&mut rest, -120, VOLUME_FINE_STEP), -1);
    }

    #[test]
    fn vertical_volume_coordinates_increase_upwards_and_clamp_at_both_ends() {
        let span = VolumeTrack {
            center_x: 200.0,
            top: 100.0,
            bottom: 300.0,
        };
        for (y, expected) in [
            (-100.0, 100),
            (100.0, 100),
            (200.0, 50),
            (299.0, 1),
            (300.0, 0),
            (500.0, 0),
            (f32::NAN, 0),
            (f32::INFINITY, 0),
        ] {
            assert_eq!(volume_percent(span, y), expected);
        }
        assert_eq!(volume_percent(VolumeTrack::default(), 1.0), 0);
    }

    #[test]
    fn volume_capsule_stays_beside_the_player_and_inside_each_screen_edge() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (left, right, width) in [
                (12.0, 372.0, 800.0),
                (428.0, 788.0, 800.0),
                (220.0, 580.0, 800.0),
                (12.0, 380.0, 392.0),
            ] {
                let (music, capsule) = volume_popover_layout(
                    Span {
                        left: left * scale,
                        right: right * scale,
                    },
                    width * scale,
                    scale,
                );
                assert!(music.left >= 0.0 && capsule.left >= 0.0);
                assert!(music.right <= width * scale && capsule.right <= width * scale);
                assert!(
                    music.right < capsule.left || capsule.right < music.left,
                    "never cover playback controls"
                );
                assert!(music.width() > capsule.width());
            }
        }
        let panel = Span {
            left: 428.0,
            right: 788.0,
        };
        let (music, capsule) = volume_popover_layout(panel, 800.0, 1.0);
        assert!(music == panel && capsule.right < music.left);
    }

    #[test]
    fn playback_timestamps_include_hours_without_affecting_short_tracks() {
        for (seconds, expected) in [
            (0, "0:00"),
            (65, "1:05"),
            (3599, "59:59"),
            (3600, "1:00:00"),
            (3661, "1:01:01"),
        ] {
            assert_eq!(media_time(seconds), expected);
        }
    }

    #[test]
    fn percentage_changes_keep_the_same_indicator_but_mute_and_device_changes_do_not() {
        let volume = Volume {
            level: 2,
            muted: false,
            percent: 40,
        };
        assert!(same_volume_indicator(
            Some(volume),
            Some(Volume {
                percent: 60,
                ..volume
            })
        ));
        assert!(!same_volume_indicator(
            Some(volume),
            Some(Volume {
                muted: true,
                ..volume
            })
        ));
        assert!(!same_volume_indicator(
            Some(volume),
            Some(Volume { level: 3, ..volume })
        ));
        assert!(!same_volume_indicator(Some(volume), None));
        assert!(!same_volume_indicator(None, Some(volume)));
    }

    #[test]
    #[ignore = "Native compositor coverage; hidden test window, no audio writes"]
    fn native_music_artwork_and_volume_fit_both_styles_and_release_drag_state() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.audio = None; // This fixture can never change the user's audio.
        bar.status.volume = Some(Volume {
            level: 2,
            muted: false,
            percent: 42,
        });
        let mut look = bar.look.clone().context("initial look")?;
        look.status = bar.status;
        look.panel = Some(Island::Music);
        look.track = Some(Track::test_fixture());
        let track = look.track.as_mut().context("player selector fixture")?;
        track.source = MediaSource::resolve("no-such-player.exe");
        track.player = 1;
        track.players = vec![
            media::Player {
                id: 1,
                name: "A very long player name · مشغل الموسيقى".into(),
                playing: true,
            },
            media::Player {
                id: 2,
                name: "Browser".into(),
                playing: false,
            },
            media::Player {
                id: 3,
                name: "Video".into(),
                playing: true,
            },
        ];
        for style in [IslandStyle::Notch, IslandStyle::Bubble] {
            look.widgets.island_style = style;
            for scale in [1.0, 1.25, 1.5, 2.0] {
                look.scale = scale;
                for (material, light, glass) in Material::ALL.into_iter().flat_map(|material| {
                    [(true, true), (false, true), (true, false), (false, false)]
                        .into_iter()
                        .map(move |(light, glass)| (material, light, glass))
                }) {
                    look.material = material;
                    look.light = light;
                    look.glass = glass;
                    bar.build(&gfx, &look)?;
                    let selector: Vec<_> = bar
                        .island_hits
                        .iter()
                        .filter_map(|hit| {
                            if let IslandAction::Player(id) = hit.action {
                                Some((id, hit.bounds))
                            } else {
                                None
                            }
                        })
                        .collect();
                    // One dot per app playing, in order, beside the controls.
                    assert_eq!(
                        selector.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                        [1, 2, 3]
                    );
                    let panel_bottom = (HEIGHT + PANEL_GAP + look.panel_height()) * scale;
                    for (_, (left, top, right, bottom)) in selector {
                        assert!(left >= bar.panel_span.left && right <= bar.panel_span.right);
                        assert!(top >= (HEIGHT + PANEL_GAP) * scale && bottom <= panel_bottom);
                        assert!(!bar.island_hits.iter().any(|hit| {
                            matches!(hit.action, IslandAction::Media(_))
                                && hit.at((left + right) / 2.0, (top + bottom) / 2.0)
                        }));
                    }
                    assert!(bar.cover.is_some());
                    assert!(bar.progress_controls.is_some());
                    let capsule = bar
                        .volume_controls
                        .as_ref()
                        .context("volume capsule should be visible with the player")?
                        .geometry;
                    let progress = bar.progress_controls.as_ref().context("progress")?;
                    let margin = progress.geometry.px(PLAYER_MARGIN);
                    assert_eq!(
                        progress.right_edge,
                        progress.geometry.width - margin,
                        "the time left ends at the player's margin"
                    );
                    assert!(
                        progress.width + 2.0 * progress.geometry.px(30.0)
                            <= progress.geometry.width - 2.0 * margin,
                        "the track leaves room for both times beside it"
                    );
                    assert!(
                        progress.geometry.left + progress.geometry.width <= capsule.left
                            || progress.geometry.left >= capsule.left + capsule.width,
                        "the volume capsule stays beside the player"
                    );
                    let brush = bar.cover.as_ref().context("missing cover")?.1.clone();
                    bar.build(&gfx, &look)?;
                    assert_eq!(bar.cover.as_ref().context("cached cover")?.1, brush);
                    let volume = bar
                        .island_hits
                        .iter()
                        .find(|hit| matches!(hit.action, IslandAction::Volume(_)))
                        .context("missing volume hit")?;
                    let (left, top, right, bottom) = volume.bounds;
                    assert!(left >= bar.panel_span.left && right <= bar.panel_span.right);
                    assert!(
                        top >= HEIGHT * scale
                            && bottom <= (HEIGHT + PANEL_GAP + look.panel_height()) * scale + 1.0
                    );
                    let geometry = bar
                        .volume_controls
                        .as_ref()
                        .context("volume controls")?
                        .geometry;
                    // Click the visible speaker's centre, not merely somewhere
                    // inside an independently specified hit rectangle.
                    let speaker = bar
                        .island_hits
                        .iter()
                        .find(|hit| {
                            hit.at(
                                geometry.left + geometry.width / 2.0,
                                geometry.top + geometry.px(155.0),
                            )
                        })
                        .context("speaker has no hit target")?;
                    assert!(matches!(speaker.action, IslandAction::Mute));
                    let slider = bar
                        .island_hits
                        .iter()
                        .find(|hit| hit.at((left + right) / 2.0, geometry.top + geometry.px(82.0)))
                        .context("slider has no hit target")?;
                    assert!(matches!(slider.action, IslandAction::Volume(_)));
                }
            }
        }
        // Commit the synthetic player to input/cache state after the layout
        // matrix. build() alone does not update the open panel or cached Look.
        bar.apply_look(&gfx, look.clone())?;
        // The artwork and the text beside it open the app; nothing else does.
        let (left, top, right, bottom) = bar.player_switch_area.context("artwork and title")?;
        let (art, middle) = (bottom - top, (top + bottom) / 2.0);
        for (x, y, opens) in [
            (left + 2.0, middle, true),
            (left + art * 1.5, middle, true),
            (right - 2.0, middle, false),
            (left + 2.0, bottom + 4.0, false),
            (left + 2.0, top - 4.0, false),
        ] {
            assert_eq!(bar.playing_at(x, y).is_some(), opens, "{x}, {y}");
        }
        bar.output_menu = Some(Vec::new()); // A click only closes the menu.
        assert!(bar.playing_at(left + 2.0, middle).is_none());
        bar.output_menu = None;
        assert!(
            bar.artist_link.is_none(),
            "only Spotify's artists are links"
        );
        // Spotify: the artist is a link of its own, underlined under the pointer.
        let mut spotify = look.clone();
        let track = spotify.track.as_mut().context("Spotify track")?;
        track.source = MediaSource::resolve("Spotify.exe");
        bar.apply_look(&gfx, spotify)?;
        let (link_left, link_top, link_right, link_bottom) =
            bar.artist_link.as_ref().context("artist link")?.hit.bounds;
        let (x, y) = (
            (link_left + link_right) / 2.0,
            (link_top + link_bottom) / 2.0,
        );
        let click = bar.playing_at(x, y).context("artist click")?;
        assert_eq!(click.artist.as_deref(), Some("Artist"));
        let art = bar
            .playing_at(left + 2.0, middle)
            .context("artwork click")?;
        assert!(art.artist.is_none() && art.source.is_spotify());
        assert!(!bar.artist_hover);
        bar.hover_artist(x, y)?;
        assert!(bar.artist_hover);
        bar.hover_artist(x, link_bottom + 20.0)?;
        assert!(!bar.artist_hover);
        bar.apply_look(&gfx, look.clone())?;
        assert!(bar.artist_link.is_none());
        let image = Arc::new(muelle_shell::icons::IconImage {
            width: 8,
            height: 8,
            bgra: [20, 40, 80, 255].repeat(64),
        });
        look.track.as_mut().context("track")?.artwork = Some(image.clone());
        bar.build(&gfx, &look)?;
        assert!(
            bar.cover
                .as_ref()
                .and_then(|(source, _)| source.as_ref())
                .is_some_and(|source| Arc::ptr_eq(source, &image))
        );
        // Compare the old full redraw path with retained updates without ever
        // writing the real audio endpoint. Tree identity is the regression
        // assertion; timings are informational, not a flaky speed threshold.
        let started = Instant::now();
        for step in 0..64 {
            bar.status.volume = Some(Volume {
                level: 2,
                muted: false,
                percent: 40 + step % 20,
            });
            look.status = bar.status;
            bar.build(&gfx, &look)?;
        }
        let full_redraw = started.elapsed();
        bar.look = Some(look.clone());
        let root = bar.surface.Children()?.First()?.Current()?;
        let mut update = look.track.clone().context("track for progress update")?;
        update.timeline = Track::test_fixture().timeline;
        bar.media = Some(media::Watch::test_snapshot(update));
        bar.media_changed(&gfx)?;
        assert_eq!(
            bar.surface.Children()?.First()?.Current()?,
            root,
            "position events retain the visual tree"
        );
        bar.visible = true; // The native window stays hidden throughout the fixture.
        bar.revealed = true;
        bar.sync_progress_watch();
        assert!(bar.progress_timer);
        bar.visible = false;
        bar.sync_progress_watch();
        assert!(
            !bar.progress_timer,
            "hidden popups must have no progress timer"
        );
        let started = Instant::now();
        for step in 0..64 {
            bar.apply_volume_reading(
                &gfx,
                Some(Volume {
                    level: 2,
                    muted: false,
                    percent: 40 + step % 20,
                }),
            )?;
            assert_eq!(bar.surface.Children()?.First()?.Current()?, root);
            assert_eq!(
                bar.volume_controls
                    .as_ref()
                    .context("retained volume")?
                    .label_percent,
                40 + step % 20
            );
        }
        eprintln!(
            "64 volume updates: full redraw {:?}, retained {:?} (no audio writes)",
            full_redraw,
            started.elapsed()
        );
        let span = VolumeTrack {
            center_x: 200.0,
            top: 100.0,
            bottom: 300.0,
        };
        bar.volume_drag = Some(span); // No SetCapture in a test.
        bar.queue_volume(span, 260.0);
        bar.pointer_moved(&gfx, 999.0, 140.0)?;
        let player = bar.surface.Children()?.First()?.Current()?;
        bar.refresh_backdrops(&gfx)?;
        assert_eq!(bar.surface.Children()?.First()?.Current()?, player);
        assert!(bar.volume_drag.is_some());
        assert_eq!(bar.pending_volume, Some(80));
        assert_eq!(
            bar.volume_controls
                .as_ref()
                .context("immediate percentage")?
                .label_percent,
            80
        );
        assert_eq!(
            bar.volume_controls
                .as_ref()
                .context("immediate fill")?
                .position_percent,
            Some(80)
        );
        let controls = bar.volume_controls.as_ref().context("vertical fill")?;
        assert!((controls.fill.Size()?.Y - controls.height * 0.8).abs() < 0.01);
        assert!(
            (controls.fill.Offset()?.Y + controls.fill.Size()?.Y - controls.height).abs() < 0.01,
            "fill stays attached to the bottom"
        );
        let label = controls.value.Size()?;
        assert!(
            (controls.value.Offset()?.X + label.X / 2.0 - controls.geometry.width / 2.0).abs()
                < 0.01
        );
        // An endpoint acknowledgement must not drag the fill backwards while
        // a newer pointer target is still waiting for its coalesced write.
        bar.apply_volume_reading(
            &gfx,
            Some(Volume {
                level: 2,
                muted: false,
                percent: 50,
            }),
        )?;
        assert_eq!(
            bar.volume_controls
                .as_ref()
                .context("optimistic fill")?
                .position_percent,
            Some(80)
        );
        assert_eq!(bar.surface.Children()?.First()?.Current()?, root);
        assert!(bar.release_volume(Some(300.0))?);
        assert!(bar.pending_volume.is_none() && bar.volume_drag.is_none());
        assert!(!bar.release_volume(None)?);
        assert!(bar.release_volume(Some(200.0))?); // Late up after capture loss/timer.
        assert!(!bar.release_volume(Some(200.0))?);
        bar.status.volume = None;
        look.status = bar.status;
        // Wallpaper/DWM changes renew only the host sample. Cached content and
        // the open music popup remain intact when the theme itself is unchanged.
        bar.look = Some(look.clone());
        let previous_material = bar.surface.Children()?.First()?.Current()?;
        bar.refresh_backdrops(&gfx)?;
        assert!(bar.look.as_ref() == Some(&look));
        bar.apply_look(&gfx, look.clone())?;
        assert_eq!(
            bar.surface.Children()?.First()?.Current()?,
            previous_material
        );
        bar.build(&gfx, &look)?;
        assert!(
            !bar.island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Volume(_) | IslandAction::Mute))
        );
        let track = look.track.as_mut().context("track")?;
        track.timeline = None;
        track.players.truncate(1);
        bar.apply_look(&gfx, look)?;
        assert!(bar.progress_controls.is_none() && !bar.progress_timer);
        assert!(
            !bar.island_hits
                .iter()
                .any(|hit| matches!(hit.action, IslandAction::Player(_)))
        );
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows composition; hidden window and no provider requests"]
    fn opencode_only_measured_go_appears_in_both_island_styles() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        // SAFETY: The dispatcher and hidden composition objects belong to this thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        let mut look = bar.look.clone().context("initial look")?;
        look.track = None;
        look.active_providers = ActiveProviders::default();
        look.active_providers.0[Provider::OpenCode as usize] = true;
        // Yesterday's saved quota is not evidence that Codex is running now.
        look.usage.providers[Provider::Codex as usize] = ProviderUsage {
            state: State::Ready,
            windows: vec![usage::Window {
                label: None,
                minutes: 300,
                used_percent: 42,
                resets_at: None,
            }],
            fetched_at: Some(std::time::SystemTime::now() - Duration::from_secs(24 * 60 * 60)),
        };
        let quota: Vec<_> = [300, 10_080, 43_200]
            .into_iter()
            .map(|minutes| usage::Window {
                label: None,
                minutes,
                used_percent: 15,
                resets_at: Some(chrono::Utc::now() + chrono::Duration::hours(2)),
            })
            .collect();
        for style in [IslandStyle::Notch, IslandStyle::Bubble] {
            look.widgets.island_style = style;
            for scale in [1.0, 1.25, 1.5, 2.0] {
                look.scale = scale;
                for (light, glass) in [(true, true), (false, true), (true, false), (false, false)] {
                    look.light = light;
                    look.glass = glass;
                    look.panel = Some(Island::Usage);
                    look.usage_enabled = true;
                    look.usage.providers[Provider::OpenCode as usize] = ProviderUsage::default();
                    bar.apply_look(&gfx, look.clone())?;
                    assert!(bar.island_hits.is_empty() && bar.panel.is_none());
                    assert_eq!(bar.triggers_span.width(), 0.0);
                    look.usage.providers[Provider::OpenCode as usize] = ProviderUsage {
                        state: State::Ready,
                        windows: quota.clone(),
                        fetched_at: Some(std::time::SystemTime::now()),
                    };
                    bar.apply_look(&gfx, look.clone())?;
                    let current = bar.look.as_ref().context("rendered Go")?;
                    let providers = island_providers(current);
                    assert_eq!(providers.len(), 1);
                    assert!(providers.iter().all(|entry| entry.0 == Provider::OpenCode));
                    assert_eq!(
                        current.panel_content_height(),
                        74.0 + ISLAND_ROW_HEIGHT + 26.0
                    );
                    assert!(bar.panel_span.width() > 0.0);
                    assert!(
                        bar.island_hits
                            .iter()
                            .any(|hit| matches!(hit.action, IslandAction::Toggle(Island::Usage)))
                    );
                    assert!(
                        bar.island_hits
                            .iter()
                            .any(|hit| matches!(hit.action, IslandAction::Refresh))
                    );
                }
            }
        }
        // Removing Go credentials/quota closes its open popup and removes the trigger.
        look.usage.providers[Provider::OpenCode as usize] = ProviderUsage {
            state: State::SignIn,
            ..ProviderUsage::default()
        };
        bar.apply_look(&gfx, look)?;
        assert!(bar.panel.is_none() && bar.panel_span.width() == 0.0);
        assert!(bar.island_hits.is_empty() && bar.usage_viewport.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows desktop composition; keeps the bar hidden"]
    fn accessory_opt_out_blocks_startup_resume_and_retry() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, true, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        assert!(!bar.accessories_enabled && bar.accessories.is_none());
        bar.restart_accessories(&gfx)?;
        bar.tick(&gfx)?;
        assert!(bar.accessories.is_none());
        bar.set_accessories_enabled(&gfx, true)?;
        assert!(bar.accessories.is_some());
        bar.set_accessories_enabled(&gfx, false)?;
        bar.accessory_retry_at = Instant::now() - Duration::from_secs(1);
        bar.restart_accessories(&gfx)?;
        bar.tick(&gfx)?;
        assert!(!bar.accessories_enabled && bar.accessories.is_none());
        assert!(
            bar.look
                .as_ref()
                .is_some_and(|look| look.accessories == [None, None])
        );
        Ok(())
    }

    #[test]
    fn accessory_status_ignores_hidden_metadata_and_hides_incomplete_readings() {
        use muelle_shell::accessories::{Device, State};
        let mut snapshot = AccessorySnapshot {
            state: State::Ready,
            ..Default::default()
        };
        assert_eq!(accessory_readings(&snapshot), [None, None]);
        snapshot.devices = vec![
            Device {
                id: "mouse".into(),
                name: "Mouse".into(),
                kind: AccessoryKind::Mouse,
                percent: Some(0),
                conflicting: false,
                active_audio: false,
            },
            Device {
                id: "headset".into(),
                name: "Headset".into(),
                kind: AccessoryKind::Headset,
                percent: None,
                conflicting: false,
                active_audio: true,
            },
        ];
        let before = accessory_readings(&snapshot);
        assert!(before[0].is_some_and(|reading| reading.percent == Some(0)));
        assert!(before[1].is_some_and(|reading| reading.percent.is_none()));
        snapshot.devices[0].name = "New name".into();
        assert!(accessory_readings(&snapshot) == before);
        for state in [State::Loading, State::Unavailable] {
            snapshot.state = state;
            assert_eq!(accessory_readings(&snapshot), [None, None]);
        }
    }

    #[test]
    #[ignore = "Requires Windows desktop composition; keeps the test bar hidden"]
    fn accessory_indicators_render_without_controls_or_popups() -> Result<()> {
        use anyhow::Context;
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, true, true, MenuBarWidgets::default())?;
        bar.set_visible(false)?;
        bar.accessories = None;
        let mut look = bar.look.clone().context("missing initial menu bar")?;
        look.track = None;
        for (scale, material) in [1.0, 1.25, 1.5, 2.0].into_iter().zip(Material::ALL) {
            for light in [true, false] {
                for glass in [true, false] {
                    look.scale = scale;
                    look.material = material;
                    look.light = light;
                    look.glass = glass;
                    look.accessories = [None, None];
                    bar.build(&gfx, &look)?;
                    let root: ContainerVisual =
                        bar.surface.Children()?.First()?.Current()?.cast()?;
                    let empty_visuals = root.Children()?.Count()?;
                    let controls = bar.zones.len();
                    look.accessories = [
                        Some(AccessoryReading {
                            kind: AccessoryKind::Mouse,
                            percent: Some(76),
                        }),
                        Some(AccessoryReading {
                            kind: AccessoryKind::Headset,
                            percent: Some(58),
                        }),
                    ];
                    bar.build(&gfx, &look)?;
                    let root: ContainerVisual =
                        bar.surface.Children()?.First()?.Current()?.cast()?;
                    assert_eq!(root.Children()?.Count()?, empty_visuals + 4);
                    assert_eq!(bar.zones.len(), controls);
                    assert!(bar.island_hits.is_empty());
                    assert!(bar.outside_click_hook.is_none());
                    assert_eq!(bar.panel, None);
                }
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows desktop composition"]
    fn changing_ui_language_redraws_unchanged_menu_bar_content() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        struct RestoreLanguage(Language);
        impl Drop for RestoreLanguage {
            fn drop(&mut self) {
                strings::set_language(self.0);
            }
        }
        let _restore = RestoreLanguage(strings::language());
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        strings::set_language(Language::Es);
        let mut bar = MenuBar::create(&gfx, false, true, true, MenuBarWidgets::default())?;
        assert!(
            bar.look
                .as_ref()
                .is_some_and(|look| look.language == Language::Es)
        );
        for language in [
            Language::En,
            Language::Fr,
            Language::Zh,
            Language::Hi,
            Language::Ar,
            Language::Bn,
            Language::Pt,
            Language::Es,
        ] {
            let previous = bar.surface.Children()?.First()?.Current()?;
            strings::set_language(language);
            bar.refresh(&gfx)?;
            assert_ne!(
                previous,
                bar.surface.Children()?.First()?.Current()?,
                "translation-only changes must rebuild the content"
            );
            assert!(
                bar.look
                    .as_ref()
                    .is_some_and(|look| look.language == language)
            );
            // Exercise Windows shaping/font fallback and compact surface bounds,
            // including mixed Arabic + Latin text and Hindi/Bengali conjuncts.
            for text in [
                strings::text().usage_title,
                strings::text().media_title,
                strings::text().usage_claude_sign_in,
            ] {
                let label = gfx.text_brush_fitted(text, 1.0, 13.0, false, Ink::Dark, 160.0)?;
                assert!(label.width > 0.0 && label.width <= 160.0);
                assert!(label.height > 0.0 && label.height < 100.0);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows desktop composition"]
    fn auto_hidden_bar_can_reveal_and_hide_repeatedly() -> Result<()> {
        use windows::Win32::{
            System::WinRT::{
                CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
            UI::WindowsAndMessaging::IsWindowVisible,
        };
        // SAFETY: The dispatcher and bar belong to this test thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, true, true, MenuBarWidgets::default())?;
        assert!(
            !unsafe { IsWindowVisible(bar.hwnd) }.as_bool(),
            "auto-hide must apply before the first frame"
        );
        bar.set_auto_hide(true)?;
        for _ in 0..3 {
            assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            assert_eq!(
                bar.surface.Opacity()?,
                0.0,
                "hidden content must stay transparent"
            );
            let point = POINT {
                x: (bar.bounds.left + bar.bounds.right) / 2,
                y: bar.bounds.top,
            };
            bar.edge_rested(&gfx, point)?;
            assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            // A queued leave from before the reveal must not hide it while
            // the pointer is still at the edge, including its first pixel.
            bar.pointer_left_at(&gfx, point)?;
            assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            let surface = bar.surface.clone();
            bar.set_app_name(&gfx, "Muelle regression test")?;
            assert_eq!(
                bar.surface, surface,
                "redraws must preserve the animation parent"
            );
            let outside = POINT {
                y: bar.bounds.bottom,
                ..point
            };
            bar.pointer_left_at(&gfx, outside)?;
            if bar.hide_until.is_some() {
                // Returning during the exit cancels it. Its already queued
                // completion must not close the bar after that reversal.
                bar.pointer_left_at(&gfx, point)?;
                let old_epoch = bar.animation_epoch;
                bar.finish_hide_at(
                    &gfx,
                    Instant::now() + Duration::from_secs(1),
                    outside,
                    Some(old_epoch.wrapping_sub(1)),
                )?;
                assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
                bar.pointer_left_at(&gfx, outside)?;
                // An old completion must also be ignored during a newer exit.
                bar.finish_hide_at(
                    &gfx,
                    Instant::now() + Duration::from_secs(1),
                    outside,
                    Some(old_epoch),
                )?;
                assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
                let epoch = bar.animation_epoch;
                bar.finish_hide_at(&gfx, Instant::now(), outside, None)?;
                assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
                bar.finish_hide_at(&gfx, Instant::now(), outside, Some(epoch))?;
            }
        }
        assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        bar.set_auto_hide(false)?;
        assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        bar.set_auto_hide(true)?;
        assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        bar.edge_rested(
            &gfx,
            POINT {
                x: bar.bounds.right / 2,
                y: bar.bounds.top,
            },
        )?;
        bar.set_visible(false)?;
        assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        assert!(bar.hide_until.is_none());
        bar.set_visible(true)?;
        assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows desktop composition; runs visible transitions"]
    fn compositor_completion_hides_only_the_current_exit() -> Result<()> {
        use windows::Win32::{
            System::WinRT::{
                CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
            UI::WindowsAndMessaging::{
                DispatchMessageW, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
            },
        };
        // SAFETY: The dispatcher, queue, window and compositor are test-owned.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let mut bar = MenuBar::create(&gfx, false, true, true, MenuBarWidgets::default())?;
        bar.set_app_name(&gfx, "Muelle animation test")?;
        bar.set_auto_hide(true)?;
        let inside = POINT {
            x: bar.bounds.left + 100,
            y: bar.bounds.top,
        };
        let outside = POINT {
            y: bar.bounds.bottom + 50,
            ..inside
        };
        let pump = |bar: &mut MenuBar, duration: Duration, point: POINT| -> Result<usize> {
            let until = Instant::now() + duration;
            let mut completions = 0;
            let mut msg = MSG::default();
            while Instant::now() < until {
                // Pump the dispatcher so real compositor completion events run.
                // Pointer state is deterministic; no mouse input is injected.
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    if msg.hwnd == bar.hwnd && msg.message == HIDE_ANIMATION_DONE {
                        completions += 1;
                        bar.finish_hide_at(&gfx, Instant::now(), point, Some(msg.wParam.0))?;
                    } else if msg.hwnd == bar.hwnd
                        && msg.message == WM_TIMER
                        && msg.wParam.0 == HIDE_ANIMATION_TIMER
                    {
                        bar.finish_hide_at(&gfx, Instant::now(), point, None)?;
                    } else {
                        unsafe { DispatchMessageW(&msg) };
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(completions)
        };
        pump(&mut bar, Duration::from_millis(300), outside)?;
        for _ in 0..3 {
            bar.hover(&gfx, true)?;
            pump(&mut bar, Duration::from_millis(500), inside)?;
            assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            bar.hover(&gfx, false)?;
            if system::animations_enabled() {
                assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            }
            let completions = pump(&mut bar, Duration::from_millis(500), outside)?;
            if system::animations_enabled() {
                assert_eq!(completions, 1, "exit must complete through the compositor");
            }
            assert!(!unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
            assert_eq!(bar.surface.Opacity()?, 0.0);
        }
        Ok(())
    }

    #[test]
    fn clicking_usage_replaces_music_and_clicking_again_closes_it() {
        let open = toggle_panel(Some(Island::Music), Island::Usage);
        assert_eq!(open, Some(Island::Usage));
        assert_eq!(toggle_panel(open, Island::Usage), None);
    }

    #[test]
    fn usage_panel_covers_the_last_provider_even_when_the_trigger_is_wide() {
        let screen = 1920.0;
        let triggers = trigger_layout(
            Span {
                left: 210.0,
                right: 1540.0,
            },
            screen / 2.0,
            1.25,
            true,
            5,
        );
        let Some(usage) = triggers[1].1 else {
            panic!("Usage trigger should fit");
        };
        let panel = panel_span(usage, screen, 550.0);
        assert!(panel.left <= usage.left && panel.right >= usage.right);
    }

    #[test]
    fn narrow_bar_still_gives_each_trigger_its_own_clickable_span() {
        let bounds = Span {
            left: 200.0,
            right: 390.0,
        };
        let [(_, Some(music)), (_, Some(usage))] = trigger_layout(bounds, 300.0, 1.5, true, 3)
        else {
            panic!("Both triggers should fit");
        };
        assert!(
            music.left >= bounds.left && music.right < usage.left && usage.right <= bounds.right
        );
    }

    #[test]
    fn bubble_layout_aligns_to_right_status_edge_and_stays_compact() {
        let bounds = Span {
            left: 210.0,
            right: 1420.0,
        };
        let [(_, Some(short_music)), (_, Some(short_usage))] =
            bubble_trigger_layout(bounds, 1.0, Some(92.0), 2)
        else {
            panic!("Both bubble segments should fit");
        };
        let [(_, Some(long_music)), (_, Some(long_usage))] =
            bubble_trigger_layout(bounds, 1.0, Some(240.0), 2)
        else {
            panic!("Both bubble segments should fit");
        };
        assert_eq!(short_usage.right, bounds.right);
        assert_eq!(long_usage.right, bounds.right);
        assert!(short_music.width() < long_music.width());
        assert_eq!(long_music.width(), BUBBLE_MUSIC_WIDTH);
        assert!(short_music.left >= bounds.left && short_music.right < short_usage.left);

        let short_bubble = Span {
            left: short_music.left,
            right: short_usage.right,
        };
        let long_bubble = Span {
            left: long_music.left,
            right: long_usage.right,
        };
        let short_panel = bubble_panel_span(short_bubble, 1920.0, 360.0);
        let long_panel = bubble_panel_span(long_bubble, 1920.0, 360.0);
        assert_eq!(short_panel.left, long_panel.left);
        assert_eq!(short_panel.right, long_panel.right);
    }

    #[test]
    fn losing_a_session_closes_its_panel_without_opening_the_other() {
        assert_eq!(
            available_panel(Some(Island::Music), false, true, true),
            None
        );
        assert_eq!(
            available_panel(Some(Island::Usage), true, false, true),
            None
        );
        // The volume slider closes when there is no output to set.
        assert_eq!(
            available_panel(Some(Island::Volume), true, true, false),
            None
        );
        assert_eq!(
            available_panel(Some(Island::Volume), false, false, true),
            Some(Island::Volume)
        );
    }

    #[test]
    #[ignore = "Requires Windows desktop composition"]
    fn popup_surface_builds_in_both_themes_with_and_without_transparency() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };

        // SAFETY: The controller initializes the test thread's own queue.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        for (light, glass) in [(true, true), (false, true), (true, false), (false, false)] {
            let root = gfx.compositor.CreateContainerVisual()?;
            let theme = Theme::for_popup_look(appearance::Look {
                material: Material::Standard,
                light,
                glass,
                transparency: 50,
            });
            let geometry = IslandGeometry {
                left: 90.0,
                top: HEIGHT + PANEL_GAP,
                width: 360.0,
                scale: 1.0,
                light,
            };
            popup_surface(
                &gfx,
                theme,
                &root.Children()?,
                geometry,
                136.0,
                geometry.px(PANEL_RADIUS),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod mascot_tests {
    use super::*;
    use crate::usage::{ProviderUsage, Snapshot, State, Window};

    fn at(percent: Option<u8>) -> Snapshot {
        let mut snapshot = Snapshot::default();
        if let Some(percent) = percent {
            snapshot.providers[Provider::Claude as usize] = ProviderUsage {
                state: State::Ready,
                windows: vec![Window {
                    label: None,
                    minutes: 300,
                    used_percent: percent,
                    resets_at: None,
                }],
                fetched_at: None,
            };
        }
        snapshot
    }

    fn moment(before: Option<u8>, now: Option<u8>) -> Option<mascot::Act> {
        let mut active = ActiveProviders::default();
        active.0[Provider::Claude as usize] = true;
        usage_moment(&at(before), &at(now), &active).map(|(_, act)| act)
    }

    #[test]
    fn usage_moment_should_fire_only_when_a_line_is_crossed() {
        assert_eq!(moment(Some(60), Some(0)), Some(mascot::Act::Fresh));
        assert_eq!(moment(Some(85), Some(91)), Some(mascot::Act::Nervous));
        assert_eq!(moment(Some(95), Some(100)), Some(mascot::Act::Exhausted));
        // Straight to 100 is "exhausted", not "nervous".
        assert_eq!(moment(Some(50), Some(100)), Some(mascot::Act::Exhausted));
        // Staying above a line, a small reset, or the first figure: nothing.
        assert_eq!(moment(Some(92), Some(95)), None);
        assert_eq!(moment(Some(10), Some(0)), None);
        assert_eq!(moment(None, Some(0)), None);
        assert_eq!(moment(None, Some(100)), None);
    }

    #[test]
    fn usage_moment_ignores_failed_reads_and_different_quota_windows() {
        let before = at(Some(95));
        let mut after = at(Some(0));
        let mut active = ActiveProviders::default();
        active.0[Provider::Claude as usize] = true;
        after.providers[Provider::Claude as usize].windows[0].minutes = 10080;
        assert!(usage_moment(&before, &after, &active).is_none());
        after.providers[Provider::Claude as usize].windows[0].minutes = 300;
        after.providers[Provider::Claude as usize].state = State::Unavailable;
        assert!(usage_moment(&before, &after, &active).is_none());
    }

    #[test]
    fn usage_moment_ignores_out_of_order_measurements() {
        let mut before = at(Some(95));
        let mut after = at(Some(0));
        let mut active = ActiveProviders::default();
        active.0[Provider::Claude as usize] = true;
        let now = std::time::SystemTime::now();
        before.providers[Provider::Claude as usize].fetched_at = Some(now);
        after.providers[Provider::Claude as usize].fetched_at =
            now.checked_sub(std::time::Duration::from_secs(60));
        assert!(usage_moment(&before, &after, &active).is_none());
    }
}
