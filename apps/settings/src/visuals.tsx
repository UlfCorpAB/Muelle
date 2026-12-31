import type { CSSProperties, ReactNode } from "react";
import type { AppearanceMode, ClockSize, DockDensity, DockPosition, GenieSpeed, Glass, IslandStyle, LockClockFont, LockClockPlacement, LockClockStyle, MascotCharacter } from "./config";
import { MASCOT_PALETTE, MASCOT_SPRITES } from "./mascots";
import bricksClock from "./assets/clock/bricks.png";
import flipClock from "./assets/clock/flip.png";
import horizonClock from "./assets/clock/horizon.png";
import neonClock from "./assets/clock/neon.png";
import starsClock from "./assets/clock/stars.png";
import tideClock from "./assets/clock/tide.png";
import clockLayouts from "./assets/clock/styles.json";
import glassNumerals from "./assets/clock/numerals.json";
import claudeLogo from "./assets/usage/claude.svg";
import codexLogo from "./assets/usage/codex.svg";
import downloadsIcon from "./assets/icons/downloads.webp";
import explorerIcon from "./assets/icons/file-explorer.webp";
import trashIcon from "./assets/icons/recycle-bin.webp";

const PATHS = {
  size: <><rect x="3" y="9" width="6" height="6" rx="1.5" /><rect x="13" y="5" width="9" height="14" rx="2" /></>,
  magnification: <><circle cx="10" cy="10" r="6" /><path d="m15 15 5 5M7 10h6m-3-3v6" /></>,
  hide: <><path d="M3 9V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v4M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4M8 12h8m-3-3 3 3-3 3" /></>,
  bounce: <><rect x="8" y="9" width="8" height="8" rx="2" /><path d="m9 5 3-3 3 3M12 2v5M6 21h12" /></>,
  mascot: <><path d="M6 13a6 6 0 0 0 12 0v-2H6zM8 11V7m8 4V7M4 9l-2-3m18 3 2-3M6 13H3m15 0h3M6 16l-3 3m15-3 3 3" /><circle cx="8" cy="6" r="1" /><circle cx="16" cy="6" r="1" /></>,
  indicators: <><rect x="3" y="4" width="7" height="10" rx="2" /><rect x="14" y="4" width="7" height="10" rx="2" /><circle cx="6.5" cy="19" r="1" fill="currentColor" /><circle cx="17.5" cy="19" r="1" fill="currentColor" /></>,
  recents: <><path d="M4 10a8 8 0 1 1 1 8M4 4v6h6m2-3v5l3 2" /></>,
  startMenu: <><rect x="3.5" y="3.5" width="17" height="17" rx="4" />{[8.5, 12, 15.5].flatMap((y) => [8.5, 12, 15.5].map((x) => <circle key={`${x}-${y}`} cx={x} cy={y} r=".6" />))}</>,
  jumpList: <><rect x="4" y="3" width="16" height="18" rx="2" /><path d="M8 7h5M8 11h8M8 14.5h8M8 18h8" /></>,
  folder: <path d="M3 7V5a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" />,
  windows: <><rect x="3" y="3" width="13" height="11" rx="2" /><path d="M8 17v2a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-9a2 2 0 0 0-2-2" /><path d="M6 7h7" /></>,
  genie: <><path d="M4 4h16v9c0 4-8 3-8 7M4 4v9c0 4 8 3 8 7M9 21h6M7 8h10" /></>,
  clock: <><rect x="3" y="3" width="18" height="18" rx="5" /><path d="M12 7.5V12l3 2" /></>,
  lockClock: <><rect x="3" y="3" width="18" height="18" rx="4" /><path d="M9.5 7h5M7 11.5l1.5-1V17m7-5.5 1.5-1V17" /><circle cx="12" cy="12.4" r=".6" fill="currentColor" /><circle cx="12" cy="15.4" r=".6" fill="currentColor" /></>,
  menu: <><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M3 9h18m-5-3h2M6 6h1" /></>,
  music: <><path d="M9 17V5l12-2v12M9 9l12-2" /><ellipse cx="6" cy="18" rx="3" ry="2" /><ellipse cx="18" cy="16" rx="3" ry="2" /></>,
  ai: <><path d="m12 2 2.6 7.4L22 12l-7.4 2.6L12 22l-2.6-7.4L2 12l7.4-2.6z" /></>,
  headphones: <><path d="M4 14v-3a8 8 0 0 1 16 0v3" /><rect x="3" y="12" width="4" height="8" rx="2" /><rect x="17" y="12" width="4" height="8" rx="2" /></>,
  slideshow: <><rect x="7" y="3" width="14" height="12" rx="2" /><path d="M3 8v10a3 3 0 0 0 3 3h11M7.5 12.5l4-3.5 3 2.5 2-1.5 4 3" /></>,
  start: <><path d="M12 3v9M6 5a9 9 0 1 0 12 0" /></>,
  updates: <><path d="M20 8a8 8 0 0 0-14-3L3 8m0-5v5h5m-4 8a8 8 0 0 0 14 3l3-3m-5 0h5v5" /></>,
  reset: <><path d="M3 10a9 9 0 1 1 1 8M3 4v6h6" /></>,
  star: <path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2-5.5-2.9-5.5 2.9 1-6.2L3 9.6l6.2-.9z" />,
  external: <><path d="M14 3h7v7m0-7L10 14M10 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5" /></>,
} satisfies Record<string, ReactNode>;

export function SettingIcon({ name, size = 18 }: { name: keyof typeof PATHS; size?: number }) {
  return <svg viewBox="0 0 24 24" width={size} height={size} fill={name === "star" ? "#f5c344" : "none"} stroke={name === "star" ? "#d69b16" : "currentColor"} strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{PATHS[name]}</svg>;
}

/** The apps, and the Show Desktop button that is the dock's own end (`EndButton` in scene.rs). */
const MINI_ICONS = <><i /><i /><i /><i /><i /><b /></>;

const DENSITY_PREVIEW_SPACING = {
  compact: { gap: 3, padding: 2.25 },
  normal: { gap: 4.5, padding: 3.375 },
  spacious: { gap: 6, padding: 4.5 },
} satisfies Record<DockDensity, CSSProperties>;

/** A closer view for comparing spacing, independent of the desktop layout. */
export function DockDensityPreview({ density }: { density: DockDensity }) {
  return <span className="preview-density">
    <span className="preview-dock" data-density={density}
      style={DENSITY_PREVIEW_SPACING[density]}>{MINI_ICONS}</span>
  </span>;
}

/** Illustrations only: no window capture, network, timers or animation loop. */
export function DockPreview({ position, iconSize, wallpaper, density = "normal" }: { position: DockPosition; iconSize: number; wallpaper: string | null; density?: DockDensity }) {
  return <span className="preview-screen">
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <span className="preview-topbar"><i /><i /><i /></span>
    <span className="preview-window"><i /><i /><i /></span>
    <span className="preview-dock" data-position={position} data-density={density}
      style={{ "--mini-icon": `${6 + (iconSize - 32) / 16}px` } as CSSProperties}>{MINI_ICONS}</span>
  </span>;
}

/** A value of the glass at `transparency` (0 to 100): `solid` at 0, `usual`
 * (how macOS draws it) at 50 and `clear` at 100. Mirrors the dock's
 * `at_transparency`, with the same numbers below, so the preview matches. */
function veil(transparency: number, solid: number, usual: number, clear: number): number {
  const t = Math.min(Math.max(transparency, 0), 100) / 50;
  return t <= 1 ? solid + (usual - solid) * t : usual + (clear - usual) * (t - 1);
}

const alpha = (value: number) => (value / 255).toFixed(3);

/** The dock's and the bar's tints, edges and frost (see `Theme::new`). */
function glassStyle(glass: Glass, dark: boolean, transparency: number): CSSProperties {
  const at = (solid: number, usual: number, clear: number) => alpha(veil(transparency, solid, usual, clear));
  if (glass === "frosted") {
    return (dark
      ? { "--ink": "rgba(255, 255, 255, .92)", "--bar": `rgba(26, 26, 28, ${at(245, 148, 36)})`,
        "--dock": `rgba(28, 28, 31, ${at(240, 122, 26)})`, "--edge": "rgba(0, 0, 0, .4)",
        "--rim": "rgba(255, 255, 255, .15)", "--blur": "blur(5px) saturate(1.7)" }
      : { "--ink": "rgba(0, 0, 0, .72)", "--bar": `rgba(247, 247, 250, ${at(245, 140, 31)})`,
        "--dock": `rgba(247, 247, 250, ${at(240, 112, 15)})`, "--edge": "rgba(0, 0, 0, .1)",
        "--rim": "rgba(255, 255, 255, .42)", "--blur": "blur(5px) saturate(1.7)" }) as CSSProperties;
  }
  // Liquid glass is frosted lightly: less blur as it grows clearer.
  const frost = veil(transparency, 255, dark ? 217 : 209, dark ? 128 : 115) / 255;
  const blur = `blur(${(frost * 4).toFixed(1)}px) saturate(${dark ? 1.35 : 1.45})`;
  return (dark
    ? { "--ink": "rgba(255, 255, 255, .92)", "--bar": `rgba(0, 0, 5, ${at(235, 102, 0)})`,
      "--dock": `rgba(0, 0, 5, ${at(230, 77, 10)})`, "--rim": "rgba(255, 255, 255, .6)",
      "--glow": "rgba(255, 255, 255, .1)", "--blur": blur }
    : { "--ink": "rgba(0, 0, 0, .72)", "--bar": `rgba(255, 255, 255, ${at(235, 92, 0)})`,
      "--dock": `rgba(255, 255, 255, ${at(230, 31, 0)})`, "--rim": "rgba(255, 255, 255, .95)",
      "--glow": "rgba(255, 255, 255, .22)", "--blur": blur }) as CSSProperties;
}

/** One look's bar and dock over the wallpaper. Each layer carries its own
 * wallpaper: a clipped layer cannot blur what lies outside it. */
function ThemeLayer({ glass, dark, transparency, corner, wallpaper, half }: {
  glass: Glass; dark: boolean; transparency: number; corner: number; wallpaper: string | null; half?: boolean;
}) {
  // The mini dock is 15px deep: its corners as the dock's (see `Config::dock_roundness`).
  const radius = `${((Math.min(Math.max(corner, 0), 100) / 200) * 15).toFixed(2)}px`;
  return <span className="theme-layer" data-glass={glass} data-half={half ? "" : undefined}
    style={{ ...glassStyle(glass, dark, transparency), "--radius": radius,
      "--seam": `rgba(0, 0, 0, ${dark ? .4 : .18})`, "--lift": dark ? .06 : .16 } as CSSProperties}>
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <span className="theme-bar"><i /><i /><i /><b /></span>
    <span className="theme-dock">{MINI_ICONS}</span>
  </span>;
}

/** CSS material previews. The automatic mode shows both Windows palettes. */
export function ThemePreview({ glass, mode, transparency, corner, wallpaper }: {
  glass: Glass; mode: AppearanceMode; transparency: number; corner: number; wallpaper: string | null;
}) {
  const layer = { glass, transparency, corner, wallpaper };
  return <span className="preview-screen preview-theme">
    {mode === "auto"
      ? <><ThemeLayer {...layer} dark={false} /><ThemeLayer {...layer} dark half /></>
      : <ThemeLayer {...layer} dark={mode === "dark"} />}
  </span>;
}

/** Drawn by the dock itself: `scripts/Export-ClockStyles.ps1`. */
const LOCK_CLOCKS = {
  neon: neonClock, flip: flipClock, stars: starsClock, tide: tideClock, horizon: horizonClock, bricks: bricksClock,
} satisfies Record<Exclude<LockClockStyle, "glass">, string>;

/** Shares of the display's height, as in `lock_clock/placement.rs`. */
const LOCK_CLOCK_SHARE = { small: 12, medium: 18, large: 26 } satisfies Record<ClockSize, number>;

/** What can be chosen for the glass numerals. */
export interface GlassNumerals { font: LockClockFont; weight: number; translucency: number }

/** From solid white over the frosted glass of macOS, at 60, to nearly clear:
 * as `milk` and `frost` in the dock's `gfx/lock_clock.rs` look on a wallpaper. */
function glassWhite(translucency: number) {
  const clear = Math.min(Math.max(translucency, 0), 100);
  return clear < 60 ? .97 - (clear / 60) * .42 : .55 - ((clear - 60) / 40) * .45;
}

/** The lock-screen clock at 9:41, in thousandths of its numerals' height. The
 * date is written here; without one, only the
 * time is shown. */
function LockClockFace({ style, glass, placement, height, date }: {
  style: LockClockStyle; glass: GlassNumerals; placement: LockClockPlacement; height?: number; date?: string;
}) {
  const { scale, gap, date: letters } = clockLayouts[style];
  const over = date ? clockLayouts[style].over : 0;
  let width: number;
  let time: ReactNode;
  if (style === "glass") {
    // The outlines come in steps of ten.
    const numerals = glassNumerals[glass.font][Math.round(Math.min(Math.max(glass.weight, 0), 100) / 10)];
    width = numerals.width;
    time = <path className="lock-glass" d={numerals.path} fillOpacity={glassWhite(glass.translucency)} />;
  } else {
    const { width: drawn, picture: [x, y, wide, tall] } = clockLayouts[style];
    width = drawn;
    time = <image href={LOCK_CLOCKS[style]} x={x} y={y} width={wide} height={tall} />;
  }
  // Under the sun's way the date is always in the middle.
  const side = style === "horizon" ? "center" : placement;
  return <svg className="lock-clock" data-style={style} data-placement={placement} viewBox={`0 ${-over} ${width} ${1000 + over}`}
    style={height ? { height: `${(height * scale * (1000 + over)) / 1000}%` } : undefined}>
    {time}
    {date ? <text x={side === "bottomLeft" ? 0 : side === "bottomRight" ? width : width / 2} y={-gap} fontSize={letters}
      textAnchor={side === "bottomLeft" ? "start" : side === "bottomRight" ? "end" : "middle"}>{date}</text> : null}
  </svg>;
}

/** A style of the lock-screen clock, close by; without a date, a typeface. */
export function LockClockStylePreview({ style, glass, date, wallpaper }: {
  style: LockClockStyle; glass: GlassNumerals; date?: string; wallpaper: string | null;
}) {
  return <span className="preview-screen preview-lock preview-lock-style">
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <LockClockFace style={style} glass={glass} placement="center" date={date} />
  </span>;
}

/** The lock-screen clock where it is on the desktop. */
export function LockClockPreview({ style, glass, placement, size, date, wallpaper }: {
  style: LockClockStyle; glass: GlassNumerals; placement: LockClockPlacement; size: ClockSize; date: string; wallpaper: string | null;
}) {
  return <span className="preview-screen preview-lock">
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <MiniBar />
    <LockClockFace style={style} glass={glass} placement={placement} height={LOCK_CLOCK_SHARE[size]} date={date} />
    <span className="preview-dock" data-position="bottom" style={{ "--mini-icon": "6px" } as CSSProperties}>{MINI_ICONS}</span>
  </span>;
}

/** Preview pixels per sprite cell: every mascot at the same scale, as in the dock. */
const MASCOT_CELL = 2.8;

/** The dock's own mascot sprite, cell for cell, over a backdrop of its own world. */
export function MascotPreview({ character }: { character: MascotCharacter }) {
  const rows = MASCOT_SPRITES[character];
  const width = rows[0].length;
  // One rect per run of equal cells keeps the SVG small.
  const runs: { x: number; y: number; length: number; fill: string }[] = [];
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length;) {
      let end = x + 1;
      while (end < row.length && row[end] === row[x]) end += 1;
      const fill = MASCOT_PALETTE[row[x]];
      if (fill) runs.push({ x, y, length: end - x, fill });
      x = end;
    }
  });
  return <span className="preview-screen preview-screen-mascot" data-character={character}>
    <svg className="preview-mascot" viewBox={`0 0 ${width} ${rows.length}`} shapeRendering="crispEdges"
      style={{ height: `${rows.length * MASCOT_CELL}px` }}>
      {runs.map((run) => <rect key={`${run.x}-${run.y}`} x={run.x} y={run.y} width={run.length} height={1} fill={run.fill} />)}
    </svg>
  </span>;
}

/** A miniature menu bar: the app's name, status icons and the clock. */
function MiniBar({ className }: { className?: string }) {
  return <span className={className ? `mini-bar ${className}` : "mini-bar"}>
    <b className="mini-bar-app" />
    <span className="mini-bar-status"><i /><i /><i /><b /></span>
  </span>;
}

/** What plays, as the island shows it: cover, title and a waveform. */
function NowPlaying() {
  return <>
    <span className="preview-album"><svg viewBox="0 0 16 16"><path d="M6 11V4l6-1v7M6 6l6-1" /><ellipse cx="4" cy="12" rx="2" ry="1.5" /><ellipse cx="10" cy="11" rx="2" ry="1.5" /></svg></span>
    <span className="bar-song"><i /><i /></span>
    <span className="bar-wave"><i /><i /><i /><i /></span>
  </>;
}

/** The notch hangs from the bar's top edge, curving into it; the bubbles
 * sit inside the bar, one for the music and one for the AI limits. */
export function IslandPreview({ style, oled = false, wallpaper }: { style: IslandStyle; oled?: boolean; wallpaper: string | null }) {
  return <span className="preview-screen preview-screen-island" data-style={style}>
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <MiniBar />
    {style === "notch"
      ? <span className="island-notch" data-oled={oled}>
        <svg viewBox="0 0 140 26" preserveAspectRatio="none"><path d="M0 0h140c-7 0-9 3-9 8v8c0 6-4 10-10 10H19C13 26 9 22 9 16V8C9 3 7 0 0 0z" /></svg>
        <span className="island-content"><NowPlaying /></span>
      </span>
      : <span className="island-bubbles">
        <span className="island-bubble"><NowPlaying /></span>
        <span className="island-bubble"><img src={claudeLogo} alt="" /><b>40%</b></span>
      </span>}
    <span className="preview-window island-window"><i /><i /><i /></span>
  </span>;
}

export function SpeedPreview({ speed }: { speed: GenieSpeed }) {
  return <svg className="preview-speed" viewBox="0 0 120 48" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
    <rect x="20" y="4" width="36" height="24" rx="4" opacity=".65" /><path d="M20 11h36" opacity=".35" />
    <path d="M63 16c17 0 7 23 23 23m-5-4 5 4-5 3" stroke="var(--accent)" />
    {speed !== "normal" ? <path d="M12 12H5m7 6H2m10 6H5" opacity=".4" /> : null}
    {speed === "faster" ? <path d="M8 6H3m5 24H3" opacity=".25" /> : null}
    <rect x="88" y="34" width="16" height="10" rx="2" fill="var(--accent)" stroke="none" />
  </svg>;
}

/* ---------------------------------------------------------------- Menu bar
 * Small pictures of what each option adds, drawn as the bar draws it: a dark
 * glass strip with white type. Static: no timers, data or system reads. */

/** A slice of the menu bar holding `children`. */
function BarStrip({ children }: { children: ReactNode }) {
  return <span className="bar-strip">{children}</span>;
}

const BAR_ICONS = {
  mouse: <><rect x="6" y="2.5" width="12" height="19" rx="6" /><path d="M12 2.5v6" /></>,
  headset: <><path d="M4 15v-3a8 8 0 0 1 16 0v3" /><rect x="3.5" y="13" width="3.5" height="6" rx="1.5" /><rect x="17" y="13" width="3.5" height="6" rx="1.5" /><path d="M18.8 19c0 2-2 3-5 3" /><circle cx="12.5" cy="22" r="1.4" /></>,
  bell: <><path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z" /><path d="M10 20.5a2 2 0 0 0 4 0" /></>,
  start: <><rect x="4" y="4" width="7" height="7" rx="1" /><rect x="13" y="4" width="7" height="7" rx="1" /><rect x="4" y="13" width="7" height="7" rx="1" /><rect x="13" y="13" width="7" height="7" rx="1" /></>,
} satisfies Record<string, ReactNode>;

function BarIcon({ name }: { name: keyof typeof BAR_ICONS }) {
  return <svg className="bar-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">{BAR_ICONS[name]}</svg>;
}

/** The island with a song playing. */
export function MusicTilePreview() {
  return <BarStrip>
    <span className="bar-pill">
      <span className="preview-album"><svg viewBox="0 0 16 16"><path d="M6 11V4l6-1v7M6 6l6-1" /><ellipse cx="4" cy="12" rx="2" ry="1.5" /><ellipse cx="10" cy="11" rx="2" ry="1.5" /></svg></span>
      <span className="bar-song"><i /><i /></span>
      <span className="bar-wave"><i /><i /><i /><i /></span>
    </span>
  </BarStrip>;
}

/** Two providers' limits with their own logos and rings, as the island shows them. */
export function UsageTilePreview() {
  const ring = (used: number, color: string) => <svg className="bar-ring" viewBox="0 0 20 20">
    <circle cx="10" cy="10" r="7.5" fill="none" stroke="currentColor" strokeOpacity=".22" strokeWidth="2.6" />
    <circle cx="10" cy="10" r="7.5" fill="none" stroke={color} strokeWidth="2.6" strokeLinecap="round"
      strokeDasharray={`${(used / 100) * 47.1} 47.1`} transform="rotate(-90 10 10)" />
  </svg>;
  return <BarStrip>
    <span className="bar-item"><img className="bar-logo" src={claudeLogo} alt="" /><b>40%</b>{ring(40, "#d97757")}</span>
    <span className="bar-item"><img className="bar-logo" src={codexLogo} alt="" /><b>57%</b>{ring(57, "#7fb2ff")}</span>
  </BarStrip>;
}

/** A mouse and headphones with their charge, as in the bar. */
export function AccessoriesTilePreview() {
  return <BarStrip>
    <span className="bar-item"><BarIcon name="mouse" /><b>82%</b></span>
    <span className="bar-item"><BarIcon name="headset" /><b>64%</b></span>
  </BarStrip>;
}

/** CPU and memory over upload and download, as two tight columns. */
export function MonitorTilePreview() {
  return <BarStrip>
    <span className="bar-columns">
      <span><b>CPU</b> 39%</span><span><b>↑</b> 5 KB/s</span>
      <span><b>RAM</b> 83%</span><span><b>↓</b> 3 KB/s</span>
    </span>
  </BarStrip>;
}

/** The bell at the bar's end, after the clock. */
export function NotificationsTilePreview() {
  return <BarStrip>
    <span className="bar-item bar-clock"><b>10:56</b></span>
    <span className="bar-item bar-bell"><BarIcon name="bell" /><i /></span>
  </BarStrip>;
}

/** Two displays, each with its bar. */
export function DisplaysTilePreview() {
  const screen = (wide: boolean) => <span className="mini-display" data-wide={wide ? "" : undefined}>
    <span className="mini-display-bar"><i /><i /></span>
  </span>;
  return <span className="mini-displays">{screen(false)}{screen(true)}</span>;
}

export type HidingMode = "visible" | "automatic" | "intelligent";

/** How the bar or the dock hides: always there; gone until the pointer
 * reaches its edge; gone only while a window reaches under it. */
export function HidingPreview({ mode, target, wallpaper }: { mode: HidingMode; target: "bar" | "dock"; wallpaper: string | null }) {
  return <span className="preview-screen preview-hiding" data-mode={mode} data-target={target}>
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    {target === "bar"
      ? <MiniBar className="hiding-subject" />
      : <span className="preview-dock hiding-subject" data-position="bottom" style={{ "--mini-icon": "6px" } as CSSProperties}>{MINI_ICONS}</span>}
    <span className="preview-window hiding-window"><i /><i /><i /></span>
    {mode === "automatic" ? <svg className="hiding-pointer" viewBox="0 0 12 16"><path d="M1 1v12l3.2-3 2.3 5 2-.9-2.2-4.9H10z" /></svg> : null}
  </span>;
}

/** A fixed dock item with its own icon, as the dock shows it. */
export function DockItemPreview({ item }: { item: "start" | "explorer" | "downloads" | "trash" }) {
  if (item === "start") {
    return <svg className="dock-item" viewBox="0 0 48 48" aria-hidden="true">
      <defs><linearGradient id="start-tile" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stopColor="#52b8ff" /><stop offset="1" stopColor="#0a63d6" /></linearGradient></defs>
      {[[4, 4], [25, 4], [4, 25], [25, 25]].map(([x, y]) => <rect key={`${x}-${y}`} x={x} y={y} width="19" height="19" rx="2.5" fill="url(#start-tile)" />)}
    </svg>;
  }
  const icon = item === "explorer" ? explorerIcon : item === "downloads" ? downloadsIcon : trashIcon;
  return <img className="dock-item" src={icon} alt="" />;
}
