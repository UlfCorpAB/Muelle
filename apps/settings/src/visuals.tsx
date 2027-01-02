import type { CSSProperties, ReactNode } from "react";
import type { AppearanceMode, ClockSize, DockDensity, DockPosition, GenieSpeed, Glass, IslandStyle, LockClockFont, LockClockPlacement, LockClockStyle, MascotCharacter, PlainClock, StartMenuPlace } from "./config";
import { isGlassClock } from "./config";
import { type Area, isBright, useLight } from "./light";
import { MASCOT_PALETTE, MASCOT_SPRITES } from "./mascots";
import bricksClock from "./assets/clock/bricks.png";
import flipClock from "./assets/clock/flip.png";
import horizonClock from "./assets/clock/horizon.png";
import clockFaces from "./assets/clock/faces.json";
import clockLayouts from "./assets/clock/styles.json";
import glassNumerals from "./assets/clock/numerals.json";
import claudeLogo from "./assets/usage/claude.svg";
import codexLogo from "./assets/usage/codex.svg";
import downloadsIcon from "./assets/icons/downloads.webp";
import explorerIcon from "./assets/icons/file-explorer.webp";
import trashIcon from "./assets/icons/recycle-bin.webp";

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
export function glassStyle(glass: Glass, dark: boolean, transparency: number): CSSProperties {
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
  flip: flipClock, horizon: horizonClock, bricks: bricksClock,
} satisfies Record<Exclude<LockClockStyle, "glass" | "frosted" | PlainClock>, string>;

/** A style in one plain ink as the dock lays it out at 9:41, in thousandths of
 * its numerals' height: shapes, or lines as thick as `line`. */
interface FaceSide {
  width: number;
  parts: { d: string; ink?: number; line?: number; kind?: string }[];
  texts: { x: number; y: number; text: string; quiet: boolean }[];
}
interface Face {
  scale: number; over: number; under: number; date: number;
  /** Only Stack is another one in the corners. */
  sides: { center: FaceSide; left?: FaceSide; right?: FaceSide };
}
const PLAIN_CLOCKS: Record<PlainClock, Face> = clockFaces;
const isPlainClock = (style: LockClockStyle): style is PlainClock => style in PLAIN_CLOCKS;

/** Shares of the display's height, as in `lock_clock/placement.rs`. */
export const LOCK_CLOCK_SHARE = { small: 12, medium: 18, large: 26 } satisfies Record<ClockSize, number>;

/** What can be chosen for the glass numerals. */
export interface GlassNumerals { font: LockClockFont; weight: number; translucency: number }

/** From solid white to clear: as `milk` and `frost` in the dock's
 * `gfx/lock_clock.rs` look on a wallpaper. */
function glassWhite(style: "glass" | "frosted", translucency: number) {
  const clear = Math.min(Math.max(translucency, 0), 100) / 100;
  if (style === "frosted") return .24 + .73 * (1 - clear) ** 1.35;
  return clear < .6 ? .97 - (clear / .6) * .67 : .3 - ((clear - .6) / .4) * .22;
}

/** Where a clock is on the display, from how tall it is there and its shape. */
function clockArea(placement: LockClockPlacement, tall: number, shape: number): Area {
  const wide = (tall * shape * 9) / 16;
  const left = placement === "bottomLeft" ? .04 : placement === "bottomRight" ? .96 - wide : (1 - wide) / 2;
  const top = placement === "top" ? .09 : placement === "center" ? .44 - tall / 2 : .84 - tall;
  return { left, top, right: left + wide, bottom: top + tall };
}

/** A lock-screen clock in white, or in dark where the wallpaper under it is
 * bright. */
function PlainClockFace({ style, placement, height, wallpaper }: {
  style: PlainClock; placement: LockClockPlacement; height?: number; wallpaper: string | null;
}) {
  const light = useLight(wallpaper);
  const { scale, over, under, date, sides } = PLAIN_CLOCKS[style];
  const { width, parts, texts } = (placement === "bottomLeft" ? sides.left : placement === "bottomRight" ? sides.right : null) ?? sides.center;
  const whole = over + 1000 + under;
  const tall = height ? (height * scale * whole) / 1000 : undefined;
  // Close by it is in the middle of the picture, whatever its place.
  const area = tall ? clockArea(placement, tall / 100, width / whole) : { left: .13, top: .15, right: .87, bottom: .85 };
  return <svg className="lock-clock" data-style={style} data-placement={placement} data-ink={light && isBright(light, area) ? "dark" : "white"}
    viewBox={`0 ${-over} ${width} ${whole}`} style={tall ? { height: `${tall}%` } : undefined}>
    {parts.map(({ d, ink, line, kind }, index) => line
      ? <path key={index} className="lock-marks" data-kind={kind} d={d} strokeWidth={line} />
      : <path key={index} d={d} fillOpacity={ink} />)}
    {texts.map(({ x, y, text, quiet }) => <text key={text} x={x} y={y} fontSize={date} fillOpacity={quiet ? .7 : undefined}>{text}</text>)}
  </svg>;
}

/** The lock-screen clock at 9:41, in thousandths of its numerals' height. The
 * date is written here; without one, only the
 * time is shown. */
export function LockClockFace({ style, glass, placement, height, date, wallpaper }: {
  style: LockClockStyle; glass: GlassNumerals; placement: LockClockPlacement; height?: number; date?: string; wallpaper: string | null;
}) {
  if (isPlainClock(style)) return <PlainClockFace style={style} placement={placement} height={height} wallpaper={wallpaper} />;
  const { scale, gap, date: letters } = clockLayouts[style];
  const over = date ? clockLayouts[style].over : 0;
  let width: number;
  let time: ReactNode;
  if (isGlassClock(style)) {
    // The outlines come in steps of ten.
    const numerals = glassNumerals[glass.font][Math.round(Math.min(Math.max(glass.weight, 0), 100) / 10)];
    width = numerals.width;
    time = <path className="lock-glass" d={numerals.path} fillOpacity={glassWhite(style, glass.translucency)} />;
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
    <LockClockFace style={style} glass={glass} placement="center" date={date} wallpaper={wallpaper} />
  </span>;
}

/** The lock-screen clock where it is on the desktop. */
export function LockClockPreview({ style, glass, placement, size, date, wallpaper }: {
  style: LockClockStyle; glass: GlassNumerals; placement: LockClockPlacement; size: ClockSize; date: string; wallpaper: string | null;
}) {
  return <span className="preview-screen preview-lock">
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <MiniBar />
    <LockClockFace style={style} glass={glass} placement={placement} height={LOCK_CLOCK_SHARE[size]} date={date} wallpaper={wallpaper} />
    <span className="preview-dock" data-position="bottom" style={{ "--mini-icon": "6px" } as CSSProperties}>{MINI_ICONS}</span>
  </span>;
}

/** The start menu where it opens. */
export function StartMenuPreview({ place, position, wallpaper }: { place: StartMenuPlace; position: DockPosition; wallpaper: string | null }) {
  return <span className="preview-screen preview-wide">
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    <MiniBar />
    <span className="preview-start" data-place={place} data-position={position}>
      {Array.from({ length: 15 }, (_, index) => <i key={index} />)}
    </span>
    <span className="preview-dock" data-position={position} style={{ "--mini-icon": "6px" } as CSSProperties}>{MINI_ICONS}</span>
  </span>;
}

/** Preview pixels per sprite cell: every mascot at the same scale, as in the dock. */
const MASCOT_CELL = 2.8;

/** The dock's own mascot sprite, cell for cell; `cell` is the size of one. */
export function MascotSprite({ character, cell }: { character: MascotCharacter; cell: number }) {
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
  return <svg className="mascot-sprite" viewBox={`0 0 ${width} ${rows.length}`} shapeRendering="crispEdges"
    style={{ height: `${rows.length * cell}px` }}>
    {runs.map((run) => <rect key={`${run.x}-${run.y}`} x={run.x} y={run.y} width={run.length} height={1} fill={run.fill} />)}
  </svg>;
}

/** The mascot over a backdrop of its own world. */
export function MascotPreview({ character }: { character: MascotCharacter }) {
  return <span className="preview-screen preview-screen-mascot" data-character={character}>
    <MascotSprite character={character} cell={MASCOT_CELL} />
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
export function NowPlaying() {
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
