import { invoke } from "@tauri-apps/api/core";

export type IslandStyle = "notch" | "bubble";
export type IslandMaterial = "black" | "frosted";
export type GenieSpeed = "normal" | "fast" | "faster";
export type MascotCharacter = "crab" | "capybara" | "olga";
export type DockPosition = "left" | "bottom" | "right";
/** By the dock, or in the middle of its display. */
export type StartMenuPlace = "dock" | "center";
/** How the lock-screen clock looks, and where it is on the primary display. */
/** In one plain ink: white, or dark on a bright wallpaper. */
export type PlainClock = "hour" | "stack" | "passing" | "ring" | "layers" | "tall";
export type LockClockStyle = "glass" | "frosted" | "flip" | "horizon" | "bricks" | PlainClock;
/** The styles cut from glass: in a typeface, as thick and as clear as wanted. */
export const isGlassClock = (style: LockClockStyle): style is "glass" | "frosted" => style === "glass" || style === "frosted";
/** The typeface of the glass one. */
export type LockClockFont = "standard" | "rounded" | "stencil" | "serif" | "slab" | "rails";
export type LockClockPlacement = "top" | "center" | "bottomLeft" | "bottomRight";
export type ClockSize = "small" | "medium" | "large";
export type DockDensity = "compact" | "normal" | "spacious";
export type DockAutoHideSpeed = "smooth" | "normal" | "fast";
/** View of the existing two settings; saved atomically as a mutually exclusive pair. */
export type DockHidingMode = "visible" | "automatic" | "intelligent";
/** As stored. Settings offers only the two glasses; the older themes are
 * migrated to one of them, with a mode, when the file is loaded. */
export type Appearance = "auto" | "light" | "dark" | "frosted" | "clear" | "liquidGlass";
/** The glass of the dock and the menu bar. */
export type Glass = "frosted" | "liquidGlass";
/** Light or dark glass; `auto` follows Windows. */
export type AppearanceMode = "auto" | "light" | "dark";
export interface WeatherLocation { latitudeE2: number; longitudeE2: number; updatedAt: number }
export interface LocatedWeather extends WeatherLocation { city?: WeatherCity | null }
export type WeatherLocationMode = "auto" | "city";
export interface WeatherCity { label: string; latitudeE2: number; longitudeE2: number }

/** Where the dock keeps the clock widget: how far from which edge, in logical pixels. */
export interface ClockGap { from: "start" | "center" | "end"; gap: number }
export interface ClockPlace { x: ClockGap; y: ClockGap }

/** Mirrors `muelle_config::Config`. */
export interface Config {
  version: number;
  pinned: string[];
  recent: string[];
  autoHide: boolean;
  smartHide: boolean;
  iconSize: number;
  magnification: boolean;
  magnifiedSize: number;
  dockPosition: DockPosition;
  dockMonitor: string | null;
  dockEdgeGap: number;
  dockDensity: DockDensity;
  dockAutoHideSpeed: DockAutoHideSpeed;
  showStart: boolean;
  showTrash: boolean;
  showDownloads: boolean;
  pinExplorer: boolean;
  /** Muelle's own start menu. */
  startMenu?: boolean;
  startMenuPlace?: StartMenuPlace;
  /** The Windows key alone opens it. */
  startMenuKey?: boolean;
  genie: boolean;
  genieSpeed: GenieSpeed;
  showMinimized: boolean;
  showOtherWorkspaces: boolean;
  jumpLists: boolean;
  /** An analogue clock on the desktop, behind the windows. */
  desktopClock?: boolean;
  /** Chosen on the desktop itself, by its menu and by dragging it. */
  desktopClockSize?: ClockSize;
  desktopClockPlace?: ClockPlace | null;
  /** The date and the time in large numerals on the desktop. */
  lockClock?: boolean;
  lockClockStyle?: LockClockStyle;
  /** The glass style's own: how thick its numerals are and how much shows
   * through them, 0 to 100. */
  lockClockFont?: LockClockFont;
  lockClockWeight?: number;
  lockClockTranslucency?: number;
  lockClockPlacement?: LockClockPlacement;
  lockClockSize?: ClockSize;
  menuBar: boolean;
  menuBarAutoHide: boolean;
  menuBarSmartHide?: boolean;
  aiUsage: boolean;
  menuBarMusic: boolean;
  menuBarIslandStyle: IslandStyle;
  /** The notch's panels: black (default) or frosted glass. */
  menuBarIslandMaterial?: IslandMaterial;
  /** The dark notch in pure black, for OLED displays (default); off, dark glass. */
  menuBarOledNotch?: boolean;
  /** Audio outputs (Windows endpoint ids) left out of the player's output menu. */
  menuBarHiddenOutputs?: string[];
  /** Synced lyrics in the player, from LRCLIB. */
  playerLyrics?: boolean;
  /** The line being sung, in the menu bar. */
  menuBarLyrics?: boolean;
  /** The work timer's icon at all times; otherwise only while it runs. */
  menuBarTimer?: boolean;
  /** A bell at the right end of the menu bar that opens the notification center. */
  menuBarNotifications: boolean;
  /** What the clock opens (an app, shortcut or URI); null for the notification center. */
  menuBarClockTarget: string | null;
  accessoryBattery: boolean;
  weather?: boolean;
  weatherLocation?: WeatherLocation | null;
  weatherAutoCity?: WeatherCity | null;
  weatherLocationMode?: WeatherLocationMode;
  weatherCity?: WeatherCity | null;
  menuBarSystemMonitor?: boolean;
  /** The menu bar on every display, not only the primary one. */
  menuBarAllDisplays?: boolean;
  showIndicators: boolean;
  showRecents: boolean;
  bounceOnOpen: boolean;
  mascot: boolean;
  mascotCharacter?: MascotCharacter;
  mascotAlwaysVisible?: boolean;
  mascotBreakReminder?: boolean;
  checkUpdates: boolean;
  autoUpdate: boolean;
  appearance: Appearance;
  appearanceMode?: AppearanceMode;
  /** How see-through the dock and the menu bar are: 0 solid, 100 almost clear, 50 like macOS. */
  transparency?: number;
  /** How round the dock's corners are: 0 square, 100 fully round ends, 60 like macOS. */
  dockCornerRadius?: number;
  /** The menu bar's own theme; null (or missing) gives it the dock's. */
  menuBarAppearance: Appearance | null;
  /** The gallery's wallpapers one after another (off by default), changed by the dock. */
  wallpaperSlideshow?: boolean;
  /** One of SLIDESHOW_MINUTES. */
  wallpaperSlideshowMinutes?: number;
  /** The folder shown at the right of the dock, whose contents open as a menu. */
  shortcutsFolder: string | null;
}

export const ICON_SIZE = { min: 24, max: 96 } as const;
/** How long the slideshow can leave each wallpaper, as in `muelle-config`. */
export const SLIDESHOW_MINUTES = [5, 15, 30, 45, 60] as const;
export const TRANSPARENCY = { min: 0, max: 100, usual: 50 } as const;
export const CORNER_RADIUS = { min: 0, max: 100, usual: 60 } as const;

/** The glass a stored theme draws as (see `Appearance::migrated`). */
export const glassOf = (theme: Appearance | null | undefined): Glass =>
  theme === "liquidGlass" || theme === "clear" ? "liquidGlass" : "frosted";
export const DOCK_EDGE_GAP = { min: 0, max: 32 } as const;
export const MAX_MAGNIFIED_SIZE = 160;

export const loadConfig = () => invoke<Config>("get_config");
export const takeSettingsTarget = () => invoke<"weather" | null>("settings_target");
export const defaultConfig = () => invoke<Config>("default_config");
export const saveConfig = (patch: Partial<Config>, previewMascot = false) => invoke<Config>("set_config", { patch, previewMascot });
/** Shows a moving slider's clock on the desktop at once; it still has to be saved. */
export const showClockLooks = (weight?: number, translucency?: number) =>
  invoke<void>("show_clock_looks", { weight: weight ?? null, translucency: translucency ?? null });
export const getAutostart = () => invoke<boolean>("get_autostart");
/** Current Windows values for display only; never merge these into Config. */
export interface WindowsPreferences {
  animations: boolean;
  displays: { id: string; name: string; width: number; height: number; primary: boolean }[];
}

let windowsPreferencesRequest: Promise<WindowsPreferences> | undefined;
/** Coalesce overlapping focus/StrictMode reads, but reread after returning from Windows Settings. */
export const loadWindowsPreferences = () =>
  windowsPreferencesRequest ??= invoke<WindowsPreferences>("windows_preferences")
    .finally(() => { windowsPreferencesRequest = undefined; });
export const openAnimationSettings = () => invoke<void>("open_animation_settings");
/** A speaker or headphones Windows can play to now. */
export interface AudioOutput {
  id: string;
  name: string;
  /** Sound plays here now. */
  default: boolean;
}
export const loadAudioOutputs = () => invoke<AudioOutput[]>("audio_outputs");
/** Whether clicking the artist in the player can open their Spotify page. */
export type SpotifyStatus = "connected" | "disconnected" | "expired";
export const loadSpotifyStatus = () => invoke<SpotifyStatus>("spotify_status");
/** Opens Spotify's approval page; settles once the user has answered there. */
export const connectSpotify = () => invoke<SpotifyStatus>("spotify_connect");
export const disconnectSpotify = () => invoke<void>("spotify_disconnect");
export const setAutostart = (enabled: boolean) => invoke<void>("set_autostart", { enabled });
/** The folder the user picks, or null if they cancel. */
export const pickFolder = (current: string | null) =>
  invoke<string | null>("pick_folder", { current });
/** An app or shortcut for the clock to open, or null if the user cancels. */
export const pickClockTarget = (current: string | null, apps: string, all: string) =>
  invoke<string | null>("pick_clock_target", { current, apps, all });
export interface UpdateInfo {
  version: string;
  /** Release page with the notes, if the manifest has one. */
  notes: string | null;
}

/** Resolves to the newer version available, or null when up to date. */
export const checkUpdate = () => invoke<UpdateInfo | null>("check_update");
export const openReleaseNotes = (url: string) => invoke<void>("open_release_notes", { url });
/** Fixed project URL, opened only when the user asks. */
export const openRepository = () => invoke<void>("open_repository");
export const locateWeather = () => invoke<LocatedWeather>("locate_weather");
export const searchWeatherCities = (query: string) =>
  invoke<WeatherCity[]>("search_weather_cities", { query });
export const cancelWeatherLocation = () => invoke<void>("cancel_weather_location");
export const openWeatherLocationSettings = () => invoke<void>("open_weather_location_settings");
export const openWeatherAttribution = () => invoke<void>("open_weather_attribution");
let wallpaperRequest: Promise<string | null> | undefined;
/** Share overlapping reads, but let a later focus retry a missing/changed image. */
export const loadWallpaperPreview = () => {
  if (!wallpaperRequest) {
    const request = invoke<string | null>("wallpaper_preview").catch(() => null).finally(() => {
      if (wallpaperRequest === request) wallpaperRequest = undefined;
    });
    wallpaperRequest = request;
  }
  return wallpaperRequest;
};
let wallpaperSelectionRequest: Promise<number | null> | undefined;
/** Share overlapping reads from StrictMode or quick section navigation. */
export const loadWallpaperSelection = () => {
  if (wallpaperSelectionRequest) return wallpaperSelectionRequest;
  const request = invoke<number | null>("wallpaper_selection").finally(() => {
    if (wallpaperSelectionRequest === request) wallpaperSelectionRequest = undefined;
  });
  wallpaperSelectionRequest = request;
  return request;
};
export const applyWallpaper = async (id: number) => {
  await invoke<void>("apply_wallpaper", { id });
  wallpaperRequest = undefined;
  wallpaperSelectionRequest = undefined;
};
export const installUpdate = () => invoke<void>("install_update");
