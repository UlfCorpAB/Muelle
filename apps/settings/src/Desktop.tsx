import { type CSSProperties, useSyncExternalStore } from "react";
import {
  type ClockGap, type ClockPlace, type ClockSize, type Config, type DockDensity, CORNER_RADIUS, TRANSPARENCY, glassOf,
} from "./config";
import { EXAMPLE_DATE, lockClockOf } from "./pages/clocks";
import { type TopicId, TOPICS } from "./topics";
import { DockItemPreview, glassStyle, LOCK_CLOCK_SHARE, LockClockFace, MascotSprite, NowPlaying } from "./visuals";

/** The picture, in pixels. */
const WIDTH = 398;
const HEIGHT = 249;
/** The dock is drawn closer than the rest, for a change of it to show. */
const DOCK_SCALE = 0.3;
const GAPS = { compact: 2, normal: 3.5, spacious: 5 } satisfies Record<DockDensity, number>;
const APPS = ["#338fe9", "#f0b249", "#a488d5", "#70bfa4"];
/** Lengths of the weather card in icons, less than in the dock (`weather/placement.rs`). */
const WEATHER = { bottom: 3, left: 2.2, right: 2.2 };
const CLOCK_WIDGET = { small: 36, medium: 46, large: 58 } satisfies Record<ClockSize, number>;

const DARK = "(prefers-color-scheme: dark)";
/** Windows' own mode, for glass that follows it. */
const useWindowsDark = () => useSyncExternalStore(
  (changed) => {
    const query = window.matchMedia(DARK);
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  },
  () => window.matchMedia(DARK).matches,
  () => false,
);

/** Where the dock puts the widget first: the top right corner (`clock/placement.rs`). */
const WIDGET_PLACE: ClockPlace = { x: { from: "end", gap: 24 }, y: { from: "start", gap: 24 } };
/** What the bar and the dock take of the display: the widget keeps clear of them. */
const BAR = 13;
const DOCK = 34;

/** Along one axis of the display, at the scale of a 1920 pixels wide one. */
function gapStyle({ from, gap }: ClockGap, start: "left" | "top", end: "right" | "bottom", length: number, size: number): CSSProperties {
  if (from === "center") return { [start]: (length - size) / 2 };
  return { [from === "end" ? end : start]: Math.min((gap * WIDTH) / 1920, length - size) };
}

/** The desktop as the settings have it: pointing at a thing opens its topic. */
export function Desktop({ config, wallpaper, topic, onPick }: {
  config: Config; wallpaper: string | null; topic: TopicId | null; onPick: (topic: TopicId) => void;
}) {
  const windowsDark = useWindowsDark();
  const mode = config.appearanceMode ?? "auto";
  const dark = mode === "auto" ? windowsDark : mode === "dark";
  const clock = lockClockOf(config);
  const thing = (id: TopicId, lit = topic === id) => ({ "data-topic": id, "data-lit": lit || undefined, title: TOPICS[id].name });
  // The picture says nothing that the list of topics does not, so it is left
  // out for screen readers and the keyboard.
  return <div className="desktop" aria-hidden="true" {...thing("wallpaper")}
    onClick={({ target }) => {
      const picked = (target as Element).closest<HTMLElement>("[data-topic]")?.dataset.topic;
      if (picked) onPick(picked as TopicId);
    }}>
    {wallpaper ? <img className="preview-wallpaper" src={wallpaper} alt="" /> : null}
    {clock.on ? <span className="desktop-clock" {...thing("clocks")}
      style={config.dockPosition === "bottom" ? undefined : { [config.dockPosition]: DOCK - 10 }}>
      <LockClockFace style={clock.style} glass={clock.glass} placement={clock.placement} height={LOCK_CLOCK_SHARE[clock.size]}
        date={EXAMPLE_DATE} wallpaper={wallpaper} />
    </span> : null}
    {config.desktopClock ?? true ? <ClockWidget config={config} {...thing("clocks")} /> : null}
    {topic === "windows" ? <span className="desktop-window" {...thing("windows")}><i /><i /><i /></span> : null}
    {config.menuBar ? <Bar config={config} dark={dark} thing={thing} lit={topic === "glass"} /> : null}
    {topic === "start" && (config.startMenu ?? true) ? <span className="desktop-start" data-place={config.startMenuPlace ?? "dock"} data-position={config.dockPosition}
      style={glassStyle("frosted", dark, TRANSPARENCY.usual)} {...thing("start")}>
      {Array.from({ length: 15 }, (_, index) => <i key={index} style={{ background: APPS[(index * 3) % APPS.length] }} />)}
    </span> : null}
    <Dock config={config} dark={dark} topic={topic} thing={thing} />
  </div>;
}

type Thing = (id: TopicId, lit?: boolean) => { "data-topic": TopicId; "data-lit": true | undefined; title: string };

function Bar({ config, dark, thing, lit }: { config: Config; dark: boolean; thing: Thing; lit: boolean }) {
  const glass = glassOf(config.menuBarAppearance ?? config.appearance);
  return <span className="theme-bar desktop-bar" {...thing("notch", lit)}
    style={glassStyle(glass, dark, config.transparency ?? TRANSPARENCY.usual)}>
    <i /><i /><i /><b />
    {config.menuBarMusic || config.aiUsage ? <span className="desktop-notch" data-style={config.menuBarIslandStyle}
      data-oled={config.menuBarOledNotch ?? true} {...thing("notch")}>
      <svg viewBox="0 0 140 26" preserveAspectRatio="none"><path d="M0 0h140c-7 0-9 3-9 8v8c0 6-4 10-10 10H19C13 26 9 22 9 16V8C9 3 7 0 0 0z" /></svg>
      {config.menuBarMusic ? <span className="desktop-music" {...thing("music")}><NowPlaying /></span> : null}
    </span> : null}
  </span>;
}

function Dock({ config, dark, topic, thing }: { config: Config; dark: boolean; topic: TopicId | null; thing: Thing }) {
  const position = config.dockPosition;
  const upright = position !== "bottom";
  const glass = glassOf(config.appearance);
  const icon = config.iconSize * DOCK_SCALE;
  const gap = GAPS[config.dockDensity ?? "normal"];
  const depth = icon + 2 * gap + 4;
  const radius = (Math.min(Math.max(config.dockCornerRadius ?? CORNER_RADIUS.usual, 0), 100) / 200) * depth;
  const end = Math.max(depth * 0.3, radius);
  const icons = [
    ...(config.showStart ?? true ? ["start" as const] : []),
    ...(config.pinExplorer ?? true ? ["explorer" as const] : []),
    ...APPS,
    ...(config.showDownloads ?? true ? ["downloads" as const] : []),
    ...(config.showTrash ?? true ? ["trash" as const] : []),
  ];
  // Magnified around the middle while it is the dock that is looked at.
  const growth = topic === "dock" && config.magnification ? Math.max(config.magnifiedSize / config.iconSize - 1, 0) : 0;
  const sizes = icons.map((_, index) => icon * (1 + growth * Math.max(1 - Math.abs(index - (icons.length - 1) / 2) / 2.4, 0)));
  const weather = config.weather ? icon * WEATHER[position] : 0;
  const parts = icons.length + (weather ? 1 : 0);
  const length = sizes.reduce((sum, size) => sum + size, weather) + (parts + 1) * gap + 4 + end;
  // As the dock itself does, smaller when it would not fit its edge.
  const fit = Math.min(1, ((upright ? HEIGHT - 40 : WIDTH) - 20) / length);
  const px = (value: number) => `${(value * fit).toFixed(2)}px`;
  return <span className="desktop-dock" data-position={position} data-glass={glass} data-light={!dark || undefined} {...thing("dock", topic === "dock" || topic === "glass")}
    style={{
      ...glassStyle(glass, dark, config.transparency ?? TRANSPARENCY.usual),
      "--icon": px(icon), "--gap": px(gap), "--pad": px(gap + 2), "--end": px(end), "--radius": px(radius),
      "--edge-gap": `${3 + (config.dockEdgeGap ?? 8) * 0.45}px`,
      "--seam": `rgba(0, 0, 0, ${dark ? 0.4 : 0.18})`,
    } as CSSProperties}>
    {icons.map((item, index) => {
      const app = APPS.indexOf(item);
      return <span className="desktop-icon" key={item} style={{ "--size": px(sizes[index]) } as CSSProperties}
        {...(item === "start" ? thing("start") : null)}>
        {app >= 0 ? <i style={{ background: item }} />
          : <DockItemPreview item={item as "start" | "explorer" | "downloads" | "trash"} />}
        {app % 2 === 0 && config.showIndicators ? <b /> : null}
      </span>;
    })}
    {weather ? <span className="desktop-weather" style={{ [upright ? "height" : "width"]: px(weather) }} {...thing("weather")}>
      <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5" /><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2m0-14-2 2M7 17l-2 2" /></svg>
      21°
    </span> : null}
    <span className="desktop-end" />
    {config.mascot ? <span className="desktop-mascot" {...thing("mascot")}>
      <MascotSprite character={config.mascotCharacter ?? "crab"} cell={1.15} />
    </span> : null}
  </span>;
}

function ClockWidget({ config, ...thing }: { config: Config } & ReturnType<Thing>) {
  const size = CLOCK_WIDGET[config.desktopClockSize ?? "medium"];
  const { x, y } = config.desktopClockPlace ?? WIDGET_PLACE;
  return <span className="desktop-widget" {...thing} style={{
    width: size, height: size,
    ...gapStyle(x, "left", "right", WIDTH, size),
    ...gapStyle(y, "top", "bottom", HEIGHT, size),
    marginTop: config.menuBar && y.from === "start" ? BAR : 0,
    marginBottom: config.dockPosition === "bottom" && y.from === "end" ? DOCK : 0,
    marginLeft: config.dockPosition === "left" && x.from === "start" ? DOCK : 0,
    marginRight: config.dockPosition === "right" && x.from === "end" ? DOCK : 0,
  }}>
    <svg viewBox="0 0 44 44" fill="none" stroke="currentColor" strokeLinecap="round">
      <path d="M22 5v3m0 28v3M5 22h3m28 0h3" strokeWidth="1.6" opacity=".45" />
      <path d="m22 22-9.5-5.5" strokeWidth="2.6" /><path d="m22 22 3.5-13" strokeWidth="1.8" />
      <path d="m22 22 8.5 9" stroke="#ff9500" strokeWidth="1" />
    </svg>
  </span>;
}
