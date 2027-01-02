import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runInThisContext } from "node:vm";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { transformWithEsbuild } from "vite";

// Exercise the actual App and controls without WebView, registry, network or timers.
// Compilation alone cannot catch a conditional accidentally rendered as JSX text.
const source = fileURLToPath(new URL("../src/", import.meta.url));
const wallpaperCount = JSON.parse(readFileSync(new URL("../wallpapers/catalog.json", import.meta.url), "utf8")).length;
const require = createRequire(import.meta.url);
const compiled = new Map();
for (const file of readdirSync(source, { recursive: true }).filter((name) => /\.tsx?$/.test(name))) {
  const filename = path.join(source, file);
  const { code } = await transformWithEsbuild(readFileSync(filename, "utf8"), filename, {
    format: "cjs", jsx: "automatic",
  });
  compiled.set(filename, runInThisContext(`(function(require,module,exports){${code}\n})`, { filename }));
}
const texts = JSON.parse(readFileSync(path.join(source, "i18n", "en.json"), "utf8"));
const base = {
  menuBar: true, smartHide: false,
  iconSize: 48, magnifiedSize: 77,
  magnification: true, dockPosition: "bottom", genie: true, genieSpeed: "normal",
  dockDensity: "normal", dockAutoHideSpeed: "normal", showStart: true,
  showTrash: true, pinExplorer: true,
  showDownloads: true,
  showOtherWorkspaces: false,
  menuBarIslandStyle: "notch", checkUpdates: false, appearance: "auto",
  pinned: [], recent: [], shortcutsFolder: null,
};
/** Every page: a topic, or one of its tabs. */
const parts = ["dock", "behavior", "items", "start", "mascot", "weather", "notch", "contents", "music", "clocks", "numerals",
  "placement", "glass", "wallpaper", "windows", "muelle"];
const plainClocks = ["hour", "stack", "passing", "ring", "layers", "tall"];
const clockStyles = ["glass", "frosted", ...plainClocks, "flip", "horizon", "bricks"];
const clockFonts = ["standard", "rounded", "stencil", "serif", "slab", "rails"];
const settle = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
function* elements(node) {
  if (Array.isArray(node)) { for (const child of node) yield* elements(child); }
  else if (React.isValidElement(node)) { yield node; yield* elements(node.props.children); }
}

function fixture(section = "notch", config = {}, save = async () => {}, galleryNative = {}) {
  const states = [], refs = [], effects = [], timers = new Map(), calls = [], listeners = new Map(), nativeEvents = new Map();
  let settingsTarget = galleryNative.settingsTarget ?? null;
  let stateIndex = 0, refIndex = 0, nextTimer = 0, close;
  const loaded = { ...base, ...config };
  const gallery = section === "gallery";
  const weather = section === "weather-card";
  const weatherCalls = [];
  const wallpaperCalls = [], wallpaperPreviews = [], clockPicks = [], mascotPreviews = [], spotifyCalls = [], clockLooks = [];
  const browser = {
    addEventListener(event, callback) { assert.ok(!listeners.has(event)); listeners.set(event, callback); },
    removeEventListener(event) { listeners.delete(event); },
    setTimeout(callback, delay) { const id = ++nextTimer; timers.set(id, { callback, delay }); return id; },
    clearTimeout(id) { timers.delete(id); },
  };
  globalThis.window = browser;
  const hooks = {
    ...React,
    useState(initial) {
      const index = stateIndex++;
      if (!(index in states)) states[index] = !gallery && !weather && index === 0 ? { ...loaded } : !gallery && !weather && initial === "dock" ? section : initial;
      return [states[index], (value) => { states[index] = typeof value === "function" ? value(states[index]) : value; }];
    },
    useRef(initial) { const index = refIndex++; return refs[index] ??= { current: initial }; },
    useCallback(callback) { return callback; },
    useEffect(callback) { effects.push(callback); },
  };
  const nativeWindow = {
    themes: [],
    onCloseRequested(callback) { close = callback; return Promise.resolve(() => {}); },
    setTheme(theme) { this.themes.push(theme); return Promise.resolve(); },
  };
  const mocks = {
    "@tauri-apps/api/app": { getVersion: async () => "0.1.26" },
    "@tauri-apps/api/event": { listen: async (event, callback) => {
      nativeEvents.set(event, callback);
      return () => nativeEvents.delete(event);
    } },
    "@tauri-apps/api/window": { getCurrentWindow: () => nativeWindow },
    "@tauri-apps/api/core": { invoke: async (command, args) => {
      switch (command) {
        case "search_weather_cities": weatherCalls.push({ search: args.query }); return galleryNative.searchCities?.(args.query);
        case "locate_weather": weatherCalls.push("locate"); return galleryNative.locateWeather?.();
        case "cancel_weather_location": weatherCalls.push("cancel"); return;
        case "open_weather_location_settings": weatherCalls.push("privacy"); return;
        case "open_weather_attribution": weatherCalls.push("source"); return;
        case "get_config": return { ...loaded };
        case "settings_target": { const target = settingsTarget; settingsTarget = null; return target; }
        case "get_autostart": return false;
        case "windows_preferences": return { animations: true,
          displays: typeof galleryNative.displays === "function" ? galleryNative.displays() : galleryNative.displays ?? [] };
        case "wallpaper_preview": return galleryNative.preview?.() ?? null;
        case "wallpaper_selection": return typeof galleryNative.selection === "function" ? galleryNative.selection() : galleryNative.selection ?? null;
        case "apply_wallpaper": wallpaperCalls.push({ ...args }); return galleryNative.apply?.(args.id);
        case "check_update": return galleryNative.update ?? null;
        case "spotify_status": return galleryNative.spotify ?? "disconnected";
        case "spotify_connect": spotifyCalls.push("connect"); return galleryNative.connectSpotify?.() ?? "connected";
        case "spotify_disconnect": spotifyCalls.push("disconnect"); return;
        case "pick_clock_target": clockPicks.push({ ...args }); return galleryNative.clockTarget ?? null;
        case "default_config": return { ...base, autoHide: false, smartHide: true };
        case "show_clock_looks": clockLooks.push([args.weight, args.translucency]); return galleryNative.showClock?.();
        case "set_config": calls.push({ ...args.patch }); mascotPreviews.push(args.previewMascot ?? false); return save(args.patch);
        default: throw new Error(`Unexpected native call: ${command}`);
      }
    } },
  };
  const modules = new Map();
  function load(filename) {
    if (modules.has(filename)) return modules.get(filename).exports;
    if (filename.endsWith(".json")) return JSON.parse(readFileSync(filename, "utf8"));
    if (/\.(jpg|webp|svg|png)$/.test(filename)) return `file:///${filename.replaceAll("\\", "/")}`;
    const module = { exports: {} };
    modules.set(filename, module);
    compiled.get(filename)((id) => {
      if (id === "react" && (filename === path.join(source, "App.tsx") || gallery && filename === path.join(source, "WallpaperGallery.tsx") || weather && filename === path.join(source, "WeatherSettings.tsx"))) return hooks;
      // The picture only asks React whether Windows is dark; here it is not.
      if (id === "react" && filename === path.join(source, "Desktop.tsx")) return { ...React, useSyncExternalStore: () => false };
      if (id in mocks) return mocks[id];
      if (!id.startsWith(".")) return require(id);
      const resolved = path.resolve(path.dirname(filename), id);
      return load([`${resolved}.tsx`, `${resolved}.ts`, path.join(resolved, "index.ts")].find((file) => compiled.has(file)) ?? resolved);
    }, module, module.exports);
    return module.exports;
  }
  const { App } = load(path.join(source, "App.tsx"));
  const { WallpaperGallery } = load(path.join(source, "WallpaperGallery.tsx"));
  const { WeatherSettings } = load(path.join(source, "WeatherSettings.tsx"));
  function render() {
    stateIndex = refIndex = 0; effects.length = 0;
    return gallery ? WallpaperGallery({ label: texts.wallpaperGalleryTitle, texts, onApplied: (preview) => wallpaperPreviews.push(preview) })
      : weather ? WeatherSettings({ config: loaded, texts, onChange: (patch) => { Object.assign(loaded, patch); calls.push(patch); } }) : App();
  }
  function find(predicate) { const node = [...elements(render())].find(predicate); assert.ok(node); return node; }
  return {
    calls, timers, render, themes: nativeWindow.themes, wallpaperCalls, wallpaperPreviews, clockPicks, mascotPreviews, weatherCalls, spotifyCalls, clockLooks,
    load: (name) => load(path.join(source, name)),
    external(patch) { Object.assign(loaded, patch); },
    async focus() { listeners.get("focus")?.(); await settle(); },
    async weatherTarget() { settingsTarget = "weather"; nativeEvents.get("settings-navigation")?.(); await settle(); },
    async mount() { render(); const cleanup = effects.map((effect) => effect()); await settle(); return () => cleanup.forEach((fn) => fn?.()); },
    change(label, value) { find((node) => node.props.label === label && typeof node.props.onChange === "function").props.onChange(value); },
    button(text) { find((node) => node.type === "button" && node.props.children === text).props.onClick(); },
    input(label, value) { find((node) => node.type === "input" && node.props["aria-label"] === label).props.onChange({ target: { value } }); },
    submit() { find((node) => node.type === "form").props.onSubmit({ preventDefault() {} }); },
    /** Goes to a topic by the list. */
    open(key) { find((node) => node.type === "button" && node.props.className === "topic" && node.key === key).props.onClick(); },
    /** Goes to a tab of the topic. */
    tab(key) { find((node) => node.type === "button" && node.props.className === "tab" && node.key === key).props.onClick(); },
    search(typed) { find((node) => node.props.type === "search").props.onChange({ target: { value: typed } }); },
    desktop() { return find((node) => typeof node.props.onPick === "function"); },
    title() { return find((node) => node.props.className === "content-title").props.children; },
    /** What the page shows, without the weather's part, which is always at hand. */
    settings() { return [...elements(this.body())].filter((node) => "label" in node.props); },
    body() { return gallery || weather ? render() : find((node) => node.props.className === "content-body"); },
    fire(delay) { for (const [id, timer] of [...timers]) if (timer.delay === delay) { timers.delete(id); timer.callback(); } },
    async close() { let prevented = false; await close({ preventDefault() { prevented = true; } }); return prevented; },
  };
}

test("desktop previews retry on focus and follow a changed Windows wallpaper", async () => {
  let image = null;
  let reads = 0;
  const view = fixture("dock", {}, undefined, { preview: () => { reads++; return image; } });
  const cleanup = await view.mount();
  try {
    assert.equal(reads, 1);
    assert.ok(!renderToStaticMarkup(view.body()).includes("preview-wallpaper"));
    image = "data:image/png;base64,FIRST";
    await view.focus();
    assert.ok(renderToStaticMarkup(view.body()).includes(image));
    image = "data:image/png;base64,SECOND";
    await view.focus();
    const html = renderToStaticMarkup(view.body());
    assert.ok(html.includes(image));
    assert.ok(!html.includes("base64,FIRST"));
    assert.equal(reads, 3);
    assert.equal(view.timers.size, 0); // No polling while Settings is idle.
  } finally { cleanup(); }
});

test("a pending desktop preview cannot overwrite a new wallpaper chosen in Settings", async () => {
  let finish;
  const view = fixture("wallpaper", {}, undefined, { preview: () => new Promise((resolve) => { finish = resolve; }) });
  const cleanup = await view.mount();
  try {
    const gallery = [...elements(view.body())].find((node) => typeof node.props.onApplied === "function");
    assert.ok(gallery);
    const chosen = "data:image/png;base64,CHOSEN";
    gallery.props.onApplied(chosen);
    finish("data:image/png;base64,OLD");
    await settle();
    const html = renderToStaticMarkup(view.render());
    assert.ok(html.includes(chosen));
    assert.ok(!html.includes("base64,OLD"));
  } finally { cleanup(); }
});

test("each page renders only its own settings, with and without the Notch", () => {
  const markers = { dock: "dockPosition", behavior: "jumpLists", items: "dockItems", start: "startMenu", mascot: "mascotBreak",
    notch: "oledNotch", contents: "menuBarTimer", music: "audioOutputs", clocks: "lockClockStyle", numerals: "lockClockWeight",
    placement: "lockClockPlacement", glass: "transparency", wallpaper: "wallpaperSlideshow", windows: "genie", muelle: "autostart" };
  assert.deepEqual([...Object.keys(markers), "weather"].sort(), [...parts].sort());
  for (const menuBar of [true, false]) for (const part of parts) {
    const view = fixture(part, { menuBar });
    const labels = view.settings().map((node) => node.props.label);
    for (const [other, key] of Object.entries(markers)) assert.equal(labels.includes(texts[key]), other === part, `${part}: ${other}`);
    // The weather's settings are always there, and shown only on their own page.
    const weather = [...elements(view.body())].filter((node) => "hidden" in node.props);
    assert.deepEqual(weather.map((node) => node.props.hidden), [part !== "weather"]);
    assert.doesNotMatch(renderToStaticMarkup(view.body()), /undefined|\[object/);
  }
});

test("every setting is still there, each in one place", () => {
  const all = parts.flatMap((part) => fixture(part, { shortcutsFolder: "C:\\Links", menuBarAppearance: "frosted" }).settings()
    .filter((node) => "onChange" in node.props).map((node) => node.props.label)).sort();
  assert.deepEqual(all, [
    "dockPosition", "dockDensity", "size", "magnification", "magnifiedSize", "dockEdgeGap", "dockMonitor",
    "dockHidingMode", "dockAutoHideSpeed", "bounceOnOpen", "showIndicators", "showRecents", "jumpLists",
    "showStart", "pinExplorer", "showDownloads", "showTrash", "startMenu", "startMenuKey", "startMenuPlace",
    "mascotShow", "mascotCharacter", "mascotAlwaysVisible", "mascotBreak",
    "menuBarShow", "menuBarHidingMode", "islandStyle", "oledNotch", "islandMaterial",
    // The player's own page begins with its switch, too.
    "menuBarMusic", "menuBarMusic", "aiUsage", "accessoryBattery", "menuBarSystemMonitor", "menuBarNotifications", "menuBarAllDisplays",
    "menuBarTimer", "playerLyrics", "menuBarLyrics",
    "lockClock", "lockClockStyle", "desktopClock", "lockClockFont", "lockClockWeight", "lockClockTranslucency", "lockClockPlacement", "lockClockSize",
    "themeDock", "themeMode", "transparency", "cornerRadius", "menuBarThemeSame", "menuBarTheme",
    "wallpaperSlideshow", "wallpaperSlideshowInterval",
    "genie", "genieSpeed", "showMinimized", "showOtherWorkspaces", "autostart", "checkUpdates", "autoUpdate",
  ].map((key) => texts[key]).sort());
});

test("what needs something that is off offers to turn it on", async () => {
  const cases = [
    ["contents", { menuBar: false }, texts.menuBarShow, { menuBar: true }],
    ["music", { menuBar: false }, texts.menuBarShow, { menuBar: true }],
    ["numerals", { lockClock: false }, texts.turnOn, { lockClock: true }],
    ["placement", { lockClock: false }, texts.turnOn, { lockClock: true }],
    ["numerals", { lockClockStyle: "flip" }, texts.useGlass, { lockClockStyle: "glass" }],
  ];
  for (const [part, off, action, saved] of cases) {
    const view = fixture(part, off);
    const unmount = await view.mount();
    try {
      const need = () => [...elements(view.body())].filter((node) => typeof node.props.onAction === "function");
      assert.deepEqual(need().map((node) => node.props.action), [action], part);
      assert.ok(view.settings().filter((node) => "open" in node.props).every((node) => node.props.open === false), part);
      need()[0].props.onAction();
      view.fire(60); await settle();
      assert.deepEqual(view.calls, [saved]);
      assert.deepEqual(need(), [], part);
      assert.ok(view.settings().some((node) => node.props.open === true), part);
    } finally { unmount(); }
  }
  // The placement of any style, and the numerals of glass, need nothing.
  for (const [part, config] of [["placement", { lockClockStyle: "flip" }], ["numerals", {}], ["numerals", { lockClockStyle: "frosted" }], ["contents", {}], ["music", {}]]) {
    assert.ok(![...elements(fixture(part, config).body())].some((node) => "onAction" in node.props), part);
  }
});

test("each topic keeps the tab it was left on, and the list says where one is", async () => {
  const view = fixture("dock");
  const unmount = await view.mount();
  const current = () => [...elements(view.render())].filter((node) => node.type === "button" && node.props["aria-current"]).map((node) => node.key);
  try {
    assert.deepEqual(current(), ["dock", "dock"]);
    view.tab("behavior");
    assert.deepEqual(current(), ["dock", "behavior"]);
    view.open("mascot");
    assert.deepEqual([current(), view.title()], [["mascot"], texts.mascot], "a topic without tabs");
    view.desktop().props.onPick("dock");
    assert.deepEqual([current(), view.title()], [["dock", "behavior"], texts.dock]);
    assert.deepEqual(view.calls, []);
  } finally { unmount(); }
});

const pointedAt = (view) => [...renderToStaticMarkup(view.desktop()).matchAll(/data-topic="(\w+)"/g)].map(([, topic]) => topic).sort();

test("the desktop shows what is on, each thing leading to its topic", () => {
  assert.deepEqual(pointedAt(fixture("muelle", { mascot: true, weather: true, menuBarMusic: true })),
    ["clocks", "clocks", "dock", "mascot", "music", "notch", "notch", "start", "wallpaper", "weather"]);
  const off = { menuBar: false, lockClock: false, desktopClock: false, mascot: false, weather: false,
    showStart: false, showTrash: false, showDownloads: false, pinExplorer: false };
  assert.deepEqual(pointedAt(fixture("muelle", off)), ["dock", "wallpaper"]);
  assert.deepEqual(pointedAt(fixture("notch", { ...off, menuBar: true })), ["dock", "notch", "wallpaper"], "a bar with nothing in a notch");
  assert.deepEqual(pointedAt(fixture("notch", { ...off, menuBar: true, aiUsage: true })), ["dock", "notch", "notch", "wallpaper"]);
  // What shows only while it is open is there for its own topic.
  assert.ok(pointedAt(fixture("windows", off)).includes("windows"));
  assert.ok(pointedAt(fixture("start", off)).includes("start"));
});

test("the chosen topic is lit on the desktop, and its tabs keep it so", () => {
  const lit = (part, config) => [...renderToStaticMarkup(fixture(part, { mascot: true, weather: true, menuBarMusic: true, ...config }).desktop())
    .matchAll(/data-topic="(\w+)" data-lit="true"/g)].map(([, topic]) => topic).sort();
  assert.deepEqual(lit("dock"), ["dock"]);
  assert.deepEqual(lit("items"), ["dock"]);
  assert.deepEqual(lit("start"), ["start", "start"]);
  assert.deepEqual(lit("music"), ["music"]);
  assert.deepEqual(lit("placement"), ["clocks", "clocks"]);
  assert.deepEqual(lit("glass"), ["dock", "notch"]);
  assert.deepEqual(lit("wallpaper"), ["wallpaper"]);
  assert.deepEqual(lit("muelle"), []);
});

test("a click on the desktop opens what is under the pointer", async () => {
  const view = fixture("muelle");
  const unmount = await view.mount();
  try {
    const { type: Desktop, props } = view.desktop();
    const click = (topic) => Desktop(props).props.onClick({ target: { closest: (selector) => {
      assert.equal(selector, "[data-topic]");
      return topic && { dataset: { topic } };
    } } });
    click("mascot");
    assert.equal(view.title(), texts.mascot);
    click("wallpaper");
    assert.equal(view.title(), texts.topicWallpaper);
    click(undefined);
    assert.equal(view.title(), texts.topicWallpaper);
    assert.deepEqual(view.calls, []);
  } finally { unmount(); }
});

test("the desktop follows the settings as they change", async () => {
  const view = fixture("dock", { appearance: "liquidGlass", lockClockStyle: "glass" });
  const unmount = await view.mount();
  const drawn = () => renderToStaticMarkup(view.desktop());
  const icon = () => Number(drawn().match(/--icon:([\d.]+)px/)[1]);
  try {
    assert.match(drawn(), /class="desktop-dock" data-position="bottom" data-glass="liquidGlass"/);
    const before = icon();
    view.change(texts.size, 96);
    assert.ok(icon() > before);
    view.change(texts.dockPosition, "left");
    assert.match(drawn(), /class="desktop-dock" data-position="left"/);
    view.tab("items");
    assert.ok(pointedAt(view).includes("start"));
    view.change(texts.showStart, false);
    assert.ok(!pointedAt(view).includes("start"));
    view.open("clocks");
    view.change(texts.lockClockStyle, "flip");
    assert.match(drawn(), /clock\/flip\.png/);
    view.open("glass");
    view.change(texts.theme, "frosted");
    assert.match(drawn(), /class="desktop-dock"[^>]*data-glass="frosted"/);
  } finally { unmount(); }
});

test("the desktop can be drawn from a file an older Settings left, and at every size", () => {
  const missing = Object.fromEntries(["startMenu", "startMenuPlace", "desktopClock", "desktopClockPlace", "lockClock", "lockClockStyle", "lockClockWeight",
    "dockCornerRadius", "transparency", "appearanceMode", "mascotCharacter", "dockEdgeGap", "dockDensity"].map((key) => [key, undefined]));
  for (const config of [missing, { weather: true, mascot: true, pinExplorer: true, iconSize: 24 }, { weather: true, mascot: true, iconSize: 96, magnifiedSize: 160 }]) {
    for (const dockPosition of ["bottom", "left", "right"]) for (const part of parts) {
      assert.doesNotMatch(renderToStaticMarkup(fixture(part, { ...config, dockPosition }).render()), /undefined|NaN|\[object/, `${part} ${dockPosition}`);
    }
  }
});

/** What a search shows: each place with the settings under it. */
function found(view) {
  const places = {};
  for (const section of [...elements(view.body())].filter((node) => node.type === "section")) {
    const nodes = [...elements(section)];
    const place = nodes.find((node) => node.props.className === "place").props.children;
    places[place] = [...new Set(nodes.filter((node) => "label" in node.props).map((node) => node.props.label))];
  }
  return places;
}

test("search shows the settings themselves, by name, hint, choice and place", async () => {
  const view = fixture("muelle", { mascot: true, lockClockStyle: "glass" });
  const unmount = await view.mount();
  const search = (typed) => { view.search(typed); return found(view); };
  try {
    assert.deepEqual(search("corner rad"), { [texts.topicGlass]: [texts.cornerRadius] });
    assert.deepEqual(search("RADIUS corner"), { [texts.topicGlass]: [texts.cornerRadius] }, "in any order");
    assert.ok(Object.values(search("capybara")).flat().includes(texts.mascotCharacter), "a choice's name");
    assert.ok(Object.values(search("lrclib")).flat().includes(texts.playerLyrics), "a word of the hint");
    assert.deepEqual(search("numerals font"), { [`${texts.topicClocks} › ${texts.tabNumerals}`]: [texts.lockClockFont] }, "its place");
    // It is the setting itself: it can be changed right there.
    search("corner radius");
    view.change(texts.cornerRadius, 80);
    view.fire(60); await settle();
    assert.deepEqual(view.calls, [{ dockCornerRadius: 80 }]);
    assert.equal(view.title(), texts.search);
  } finally { unmount(); }
});

test("a setting that is folded away is found with the switch it hangs on", () => {
  const view = fixture("muelle", { magnification: false, menuBar: false });
  view.search("magnified size");
  assert.deepEqual(found(view), { [`${texts.dock} › ${texts.tabLook}`]: [texts.magnification, texts.magnifiedSize] });
  view.search("oled");
  assert.deepEqual(found(view), { [`${texts.menuBar} › ${texts.tabLook}`]: [texts.menuBarShow, texts.oledNotch] });
  // On another page than its switch, it comes with the way to turn it on.
  view.search("lyrics in the player");
  assert.ok([...elements(view.body())].some((node) => node.props.action === texts.menuBarShow));
});

test("search says when there is nothing, and ends on going somewhere", async () => {
  const view = fixture("mascot");
  const unmount = await view.mount();
  const none = () => [...elements(view.body())].some((node) => node.props.className === "none");
  try {
    view.search("zebra");
    assert.ok(none());
    view.search("  ");
    assert.ok(!none());
    assert.equal(view.title(), texts.mascot, "blanks are no search");
    view.search("corner radius");
    [...elements(view.body())].find((node) => node.props.className === "place").props.onClick();
    assert.equal(view.title(), texts.topicGlass);
    assert.deepEqual(found(view), {});
    view.search("size");
    view.open("windows");
    assert.equal(view.title(), texts.windows);
    // Weather has no list of settings to look through: its own words find it.
    const shown = () => [...elements(view.body())].filter((node) => "hidden" in node.props).map((node) => node.props.hidden);
    assert.deepEqual(shown(), [true]);
    view.search("city");
    assert.deepEqual([shown(), none()], [[false], false]);
    assert.deepEqual(view.calls, []);
  } finally { unmount(); }
});

test("each topic in the list has an icon of its own, beside its name", () => {
  const list = [...elements(fixture("dock").render())].filter((node) => node.props.className === "topic").map((node) => renderToStaticMarkup(node));
  const icons = list.map((html) => html.match(/<svg class="topic-icon"[^>]*aria-hidden="true">(.+)<\/svg>/)[1]);
  assert.equal(list.length, 11);
  assert.equal(new Set(icons).size, 11);
  assert.ok(list.every((html) => /<\/svg><span class="topic-name">[^<]+<\/span>/.test(html)));
});

test("a waiting update is marked on Muelle itself, and nowhere else", async () => {
  for (const update of [null, { version: "9.9.9", notes: "https://example.test" }]) {
    const view = fixture("mascot", { checkUpdates: true }, undefined, { update });
    const unmount = await view.mount();
    try {
      const marked = [...elements(view.render())].filter((node) => node.props.className === "topic"
        && [...elements(node.props.children)].some((child) => child.props.className === "nav-badge"));
      assert.deepEqual(marked.map((node) => node.key), update ? ["muelle"] : []);
    } finally { unmount(); }
  }
});

test("both clocks are on unless switched off, in their own section alone", () => {
  const toggles = (view, label) => [...elements(view.body())]
    .filter((node) => "checked" in node.props && node.props.label === label);
  for (const saved of [undefined, true, false]) {
    for (const key of ["lockClock", "desktopClock"]) {
      const config = { [key]: saved };
      for (const section of parts.filter((part) => part !== "clocks")) {
        assert.equal(toggles(fixture(section, config), texts[key]).length, 0);
      }
      const [toggle, ...others] = toggles(fixture("clocks", config), texts[key]);
      assert.equal(others.length, 0);
      assert.equal(toggle.props.checked, saved ?? true, "a config from before the clocks means on");
    }
  }
});

test("the lock-screen clock starts as glass in the middle, and saves each choice alone", async () => {
  const view = fixture("clocks");
  const cleanup = await view.mount();
  try {
    const choice = (label) => [...elements(view.body())].find((node) => node.props.label === label && node.props.options);
    const style = choice(texts.lockClockStyle);
    assert.equal(style.props.value, "glass");
    assert.deepEqual(style.props.options.map((option) => option.value), clockStyles);
    view.change(texts.lockClockStyle, "horizon");
    view.tab("placement");
    const placement = choice(texts.lockClockPlacement);
    assert.equal(placement.props.value, "center");
    assert.deepEqual(placement.props.options.map((option) => option.value), ["top", "center", "bottomLeft", "bottomRight"]);
    assert.equal(choice(texts.lockClockSize).props.value, "medium");
    view.change(texts.lockClockPlacement, "bottomLeft");
    view.change(texts.lockClockSize, "large");
    view.tab("clocks");
    view.change(texts.lockClock, false);
    for (const { delay } of [...view.timers.values()]) view.fire(delay);
    await settle();
    assert.deepEqual(Object.assign({}, ...view.calls),
      { lockClockStyle: "horizon", lockClockPlacement: "bottomLeft", lockClockSize: "large", lockClock: false });
  } finally { cleanup(); }
});

test("the gallery draws every style of the lock-screen clock, and the chosen one in each place", () => {
  const drawn = (html, style) => html.split(`data-style="${style}"`).length - 1;
  for (const chosen of clockStyles) {
    const gallery = renderToStaticMarkup(fixture("clocks", { lockClockStyle: chosen }).body());
    const places = renderToStaticMarkup(fixture("placement", { lockClockStyle: chosen }).body());
    for (const style of clockStyles) {
      assert.equal(drawn(gallery, style), 1, `${chosen}: ${style}`);
      assert.equal(drawn(places, style), style === chosen ? 4 : 0, `${chosen}: ${style}`);
      if (["glass", "frosted", ...plainClocks].includes(style)) continue;
      const [picture] = gallery.match(new RegExp(`[^"]*/clock/${style}\\.png`));
      assert.ok(readFileSync(new URL(picture)).length > 1000);
    }
    for (const place of ["top", "center", "bottomLeft", "bottomRight"]) assert.equal(places.split(`data-placement="${place}"`).length - 1, 1, place);
  }
  const html = renderToStaticMarkup(fixture("clocks").body());
  for (const style of clockStyles) {
    const name = `lockClock${style[0].toUpperCase()}${style.slice(1)}`;
    assert.ok(html.includes(texts[name]) && html.includes(texts[`${name}Hint`]), `${style}`);
  }
  assert.doesNotMatch(html, /undefined|Invalid Date/);
});

test("a clock in one ink is drawn by Settings, white until the wallpaper is known to be bright", () => {
  for (const style of plainClocks) {
    const html = renderToStaticMarkup(fixture("placement", { lockClockStyle: style }).body());
    const clocks = html.match(new RegExp(`<svg class="lock-clock" data-style="${style}".*?</svg>`, "g"));
    assert.equal(clocks.length, 4);
    for (const clock of clocks) {
      assert.match(clock, /data-ink="white"/);
      assert.ok(clock.includes("Thursday") || style === "stack" && clock.includes("Thu, April 23"), style);
      assert.match(clock, /<path /);
    }
    // Only its rows end on the side it is on.
    assert.equal(new Set(clocks.map((clock) => clock.match(/<path .*<\/text>/)[0])).size, style === "stack" ? 3 : 1, style);
    assert.equal(html.includes('data-kind="now"'), style === "ring");
  }
});

test("dark ink is for where the wallpaper is bright", () => {
  const { isBright } = fixture().load("light.ts");
  // Bright on the right half alone.
  const light = Array.from({ length: 64 * 36 }, (_, cell) => cell % 64 < 32 ? .2 : .9);
  const at = (left, right) => isBright(light, { left, top: .2, right, bottom: .6 });
  assert.equal(at(0, .5), false);
  assert.equal(at(.5, 1), true);
  assert.equal(at(.25, .75), false, "white stays as long as it can be read");
  assert.equal(at(.9, 1.4), true, "past the edge");
  assert.equal(isBright(light, { left: .99, top: .99, right: .99, bottom: .99 }), true);
});

test("only the glass clocks have a typeface, a thickness and a translucency, each saved alone", async () => {
  const { lockClockFont, lockClockWeight, lockClockTranslucency } = texts;
  const control = (from, label) => [...elements(from.body())].find((node) => node.props.label === label && "value" in node.props);
  const open = (from, label) => [...elements(from.body())].find((node) => node.props.label === label && "open" in node.props).props.open;
  for (const label of [lockClockFont, lockClockWeight, lockClockTranslucency]) {
    assert.equal(open(fixture("numerals", { lockClockStyle: "flip" }), label), false);
    assert.equal(open(fixture("numerals", { lockClockStyle: "frosted" }), label), true);
    assert.equal(open(fixture("numerals", { lockClock: false }), label), false);
    assert.equal(open(fixture("numerals"), label), true);
  }
  const view = fixture("numerals");
  assert.deepEqual([lockClockFont, lockClockWeight, lockClockTranslucency].map((label) => control(view, label).props.value), ["stencil", 75, 60]);
  assert.deepEqual(control(view, lockClockFont).props.options.map((option) => option.value), clockFonts);
  const cleanup = await view.mount();
  try {
    view.change(lockClockFont, "rails");
    view.change(lockClockWeight, 12);
    view.change(lockClockTranslucency, 100);
    for (const { delay } of [...view.timers.values()]) view.fire(delay);
    await settle();
    assert.deepEqual(Object.assign({}, ...view.calls), { lockClockFont: "rails", lockClockWeight: 12, lockClockTranslucency: 100 });
  } finally { cleanup(); }
});

test("the clock follows its sliders at once, and a drag is saved while it goes on", async () => {
  // Without a dock to show it in, it is saved all the same.
  for (const showClock of [undefined, () => { throw new Error("no dock"); }]) {
    const view = fixture("numerals", {}, async () => {}, { showClock });
    const unmount = await view.mount();
    try {
      view.change(texts.lockClockWeight, 60);
      view.change(texts.lockClockWeight, 61);
      assert.deepEqual(view.clockLooks, [[60, null], [61, null]], "every step, before any of it is saved");
      assert.equal([...view.timers.values()].filter((timer) => timer.delay === 60).length, 1);
      const [waiting] = view.timers.keys();
      view.change(texts.lockClockWeight, 62);
      assert.ok(view.timers.has(waiting), "moving on must not put the saving off");
      view.fire(60); await settle();
      assert.deepEqual(view.calls, [{ lockClockWeight: 62 }]);
      view.change(texts.lockClockTranslucency, 80);
      view.fire(60); await settle();
      assert.deepEqual(view.calls.at(-1), { lockClockTranslucency: 80 });
      assert.deepEqual(view.clockLooks.at(-1), [null, 80]);
      view.change(texts.lockClockFont, "serif");
      view.fire(60); await settle();
      assert.equal(view.clockLooks.length, 4, "only for the sliders");
    } finally { unmount(); }
  }
});

test("the glass clock is drawn in its typeface, thickness and translucency", () => {
  const drawn = new Set();
  for (const lockClockFont of clockFonts) for (const lockClockWeight of [0, 47, 100]) {
    const paths = (part) => [...renderToStaticMarkup(fixture(part, { lockClockFont, lockClockWeight }).body())
      .matchAll(/class="lock-glass" d="([^"]+)"/g)].map(([, path]) => path);
    const [chosen, ...others] = paths("clocks");
    assert.deepEqual(others, [chosen], "glass and frosted glass share their numerals");
    assert.deepEqual(paths("placement"), Array(4).fill(chosen));
    const typefaces = paths("numerals");
    assert.equal(typefaces.length, clockFonts.length);
    assert.equal(typefaces[clockFonts.indexOf(lockClockFont)], chosen);
    drawn.add(chosen);
  }
  assert.equal(drawn.size, clockFonts.length * 3);
  const white = [0, 60, 100].map((lockClockTranslucency) =>
    [...renderToStaticMarkup(fixture("clocks", { lockClockTranslucency }).body()).matchAll(/fill-opacity="([^"]+)"/g)].map(([, opacity]) => Number(opacity)));
  for (const [style, clearest] of [[0, .2], [1, .3]]) {
    const [solid, usual, clear] = white.map((opacities) => opacities[style]);
    assert.ok(solid > .9 && solid > usual && usual > clear && clear < clearest, `${style}: ${white}`);
  }
});

const wallpaperButtons = (view) => [...elements(view.body())].filter((node) => node.type === "button" && "data-wallpaper-id" in node.props);

test("the gallery bundles only offline previews and appears only on its page", () => {
  assert.equal(texts.wallpaperNames.length, wallpaperCount);
  for (const section of parts) {
    const view = fixture(section);
    const html = renderToStaticMarkup(view.body());
    assert.equal((html.match(/class="wallpaper-choice"/g) ?? []).length, section === "wallpaper" ? wallpaperCount : 0);
    if (section === "wallpaper") {
      assert.equal((html.match(/loading="lazy"/g) ?? []).length, wallpaperCount);
      assert.doesNotMatch(html, /https?:\/\//, "opening the gallery never loads remote images");
    }
    assert.deepEqual(view.wallpaperCalls, [], "rendering must never change the desktop");
  }
});

test("wallpapers follow the Windows selection and serialize rapid clicks until success", async () => {
  let finish;
  const view = fixture("gallery", {}, undefined, {
    selection: 3, apply: () => new Promise((resolve) => { finish = resolve; }),
  });
  const unmount = await view.mount();
  try {
    assert.equal(wallpaperButtons(view).find((button) => button.props["aria-pressed"]).props["data-wallpaper-id"], 3);
    const buttons = wallpaperButtons(view);
    const operation = buttons[3].props.onClick();
    await buttons[4].props.onClick(); // Simulate a second click before React repaints.
    assert.deepEqual(view.wallpaperCalls, [{ id: 4 }]);
    assert.ok(wallpaperButtons(view).every((button) => button.props.disabled));
    assert.equal(view.wallpaperPreviews.length, 0);
    finish(); await operation; await settle();
    assert.equal(wallpaperButtons(view).find((button) => button.props["aria-pressed"]).props["data-wallpaper-id"], 4);
    assert.equal(view.wallpaperPreviews.length, 1);
    assert.ok(wallpaperButtons(view).every((button) => !button.props.disabled));
  } finally { unmount(); }
});

test("a rejected wallpaper change preserves the previous selection and can be retried", async () => {
  let reject = true;
  const view = fixture("gallery", {}, undefined, {
    selection: 2, apply: async () => { if (reject) throw new Error("Windows denied the change"); },
  });
  const unmount = await view.mount();
  try {
    await wallpaperButtons(view)[8].props.onClick();
    assert.equal(wallpaperButtons(view).find((button) => button.props["aria-pressed"]).props["data-wallpaper-id"], 2);
    assert.equal(view.wallpaperPreviews.length, 0);
    assert.match(renderToStaticMarkup(view.body()), /role="alert"/);
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.wallpaperApplyError));
    reject = false;
    await wallpaperButtons(view)[8].props.onClick();
    assert.doesNotMatch(renderToStaticMarkup(view.body()), /role="alert"/);
    assert.equal(wallpaperButtons(view).find((button) => button.props["aria-pressed"]).props["data-wallpaper-id"], 9);
    assert.deepEqual(view.wallpaperCalls, [{ id: 9 }, { id: 9 }]);
  } finally { unmount(); }
});

test("a late initial wallpaper read cannot overwrite an explicit successful choice", async () => {
  let read;
  const view = fixture("gallery", {}, undefined, { selection: () => new Promise((resolve) => { read = resolve; }) });
  const unmount = await view.mount();
  try {
    await wallpaperButtons(view)[11].props.onClick();
    read(1); await settle();
    assert.equal(wallpaperButtons(view).find((button) => button.props["aria-pressed"]).props["data-wallpaper-id"], 12);
    assert.deepEqual(view.wallpaperCalls, [{ id: 12 }]);
  } finally { unmount(); }
});

test("removed wallpapers are gone and the rest keep their own names", () => {
  const removed = [15, 16, 18];
  const buttons = wallpaperButtons(fixture("gallery"));
  const ids = buttons.map((button) => button.props["data-wallpaper-id"]);
  assert.deepEqual(ids, Array.from({ length: 24 }, (_, index) => index + 1).filter((id) => !removed.includes(id)));
  const name = (id) => buttons[ids.indexOf(id)].props.title;
  assert.deepEqual([1, 14, 17, 19, 24].map(name), ["Purple peaks", "Coastal dusk", "Space station", "Summit", "Blue abstract waves"]);
  for (const id of removed) {
    const file = `desktop-${id}.jpg`;
    assert.ok(!existsSync(new URL(`../src/assets/wallpapers/${file}`, import.meta.url)));
    assert.ok(!existsSync(new URL(`../wallpapers/${file}`, import.meta.url)));
  }
});

test("the gallery follows the slideshow when Settings comes back to the front", async () => {
  let selection = 14;
  const view = fixture("gallery", {}, undefined, { selection: () => selection });
  const unmount = await view.mount();
  const pressed = () => wallpaperButtons(view).filter((button) => button.props["aria-pressed"]).map((button) => button.props["data-wallpaper-id"]);
  try {
    assert.deepEqual(pressed(), [14]);
    selection = 17; await view.focus();
    assert.deepEqual(pressed(), [17]);
    selection = null; await view.focus();
    assert.deepEqual(pressed(), [], "a removed wallpaper in use is none of these");
  } finally { unmount(); }
});

test("the slideshow is off until asked for, and saves its interval as a number", async () => {
  const minutes = ["5", "15", "30", "45", "60"];
  {
    const t = texts;
    const nodes = (view, label) => [...elements(view.body())].filter((node) => node.props.label === label);
    const view = fixture("wallpaper");
    const toggle = nodes(view, t.wallpaperSlideshow).find((node) => "checked" in node.props);
    assert.equal(toggle.props.checked, false, "a config from before the slideshow means off");
    assert.equal(nodes(view, t.wallpaperSlideshowInterval).find((node) => "open" in node.props).props.open, false);
    const interval = nodes(view, t.wallpaperSlideshowInterval).find((node) => node.props.options);
    assert.equal(interval.props.value, "30");
    assert.deepEqual(interval.props.options.map((option) => option.value), minutes);
    for (const { value, label } of interval.props.options) assert.ok(label.includes(value) && !label.includes("{"));
  }
  const view = fixture("wallpaper");
  const cleanup = await view.mount();
  try {
    view.change(texts.wallpaperSlideshow, true);
    view.change(texts.wallpaperSlideshowInterval, "45");
    for (const { delay } of [...view.timers.values()]) view.fire(delay);
    await settle();
    assert.deepEqual(Object.assign({}, ...view.calls), { wallpaperSlideshow: true, wallpaperSlideshowMinutes: 45 });
    assert.deepEqual(view.wallpaperCalls, [], "the dock changes the wallpaper, not Settings");
  } finally { cleanup(); }
});

test("Bluetooth has no duplicate setting even with an old saved visibility override", () => {
  for (const menuBarBluetooth of [false, true]) {
    const view = fixture("contents", { menuBar: true, menuBarBluetooth });
    assert.doesNotMatch(renderToStaticMarkup(view.body()), /Bluetooth/i);
  }
});

test("retired Windows status-item overrides expose no controls and create no save", async () => {
  for (const old of [null, false, true]) {
    const view = fixture("contents", { menuBarSearch: old, menuBarTaskView: old,
      menuBarWidgets: old, menuBarBatteryPercent: old });
    const unmount = await view.mount();
    try {
      const controls = [...elements(view.body())].filter((node) => "checked" in node.props);
      assert.deepEqual(controls.map((node) => node.props.label), [texts.menuBarMusic, texts.aiUsage,
        texts.accessoryBattery, texts.menuBarSystemMonitor,
        texts.menuBarNotifications, texts.menuBarAllDisplays,
        texts.menuBarTimer]);
      view.fire(60);
      await settle();
      assert.deepEqual(view.calls, []);
      assert.equal(await view.close(), false);
    } finally { unmount(); }
  }
});

test("the notifications button is opt-in and the clock target can be chosen and reset", async () => {
  const picked = "C:\\Apps\\Calendar.lnk";
  const native = { clockTarget: picked };
  const view = fixture("contents", { menuBarNotifications: undefined, menuBarClockTarget: undefined }, async () => {}, native);
  const bell = () => [...elements(view.body())].find((node) =>
    node.props.label === texts.menuBarNotifications && "checked" in node.props).props.checked;
  const markup = () => renderToStaticMarkup(view.body());
  const unmount = await view.mount();
  try {
    assert.equal(bell(), false);
    assert.match(markup(), new RegExp(texts.clockTargetDefault));
    assert.doesNotMatch(markup(), new RegExp(texts.clockTargetReset));
    view.change(texts.menuBarNotifications, true);
    view.fire(60);
    await settle();
    assert.equal(bell(), true);
    assert.deepEqual(view.calls, [{ menuBarNotifications: true }]);

    view.button(texts.clockTargetChoose);
    await settle();
    view.fire(60);
    await settle();
    assert.deepEqual(view.clockPicks, [{ current: null, apps: texts.clockTargetApps, all: texts.clockTargetAllFiles }]);
    assert.deepEqual(view.calls.at(-1), { menuBarClockTarget: picked });
    assert.ok(markup().includes(picked));

    // Cancelling the dialog changes nothing.
    native.clockTarget = null;
    view.button(texts.clockTargetChoose);
    await settle();
    view.fire(60);
    await settle();
    assert.equal(view.calls.length, 2);
    assert.equal(view.clockPicks.at(-1).current, picked);

    view.button(texts.clockTargetReset);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls.at(-1), { menuBarClockTarget: null });
    assert.match(markup(), new RegExp(texts.clockTargetDefault));
  } finally { unmount(); }
});

test("Spotify connects in the browser, waits for it, shows a failure and disconnects", async () => {
  let answer;
  const native = { connectSpotify: () => new Promise((resolve, reject) => { answer = { resolve, reject }; }) };
  const view = fixture("music", { menuBarMusic: true }, async () => {}, native);
  const markup = () => renderToStaticMarkup(view.body());
  const unmount = await view.mount();
  try {
    assert.ok(markup().includes(texts.spotifyHint.split("'")[0]));
    view.button(texts.spotifyConnect);
    await settle();
    assert.ok(markup().includes(texts.spotifyWaitingHint));
    // Coming back from the browser before approving there keeps waiting.
    await view.focus();
    assert.ok(markup().includes(texts.spotifyWaiting));
    answer.reject(new Error("denied"));
    await settle();
    await view.focus();
    assert.ok(markup().includes(texts.spotifyFailedHint));
    view.button(texts.spotifyConnect);
    answer.resolve("connected");
    await settle();
    assert.ok(markup().includes(texts.spotifyConnectedHint));
    view.button(texts.spotifyDisconnect);
    await settle();
    assert.ok(markup().includes(texts.spotifyConnect));
    assert.deepEqual(view.spotifyCalls, ["connect", "connect", "disconnect"]);
    assert.deepEqual(view.calls, []);
  } finally { unmount(); }
});

test("an expired Spotify sign-in offers to connect again", async () => {
  const view = fixture("music", { menuBarMusic: true }, async () => {}, { spotify: "expired" });
  const unmount = await view.mount();
  try {
    const markup = renderToStaticMarkup(view.body());
    assert.ok(markup.includes(texts.spotifyExpiredHint) && markup.includes(texts.spotifyReconnect));
  } finally { unmount(); }
});

test("other workspaces are opt-in and save without changing other window preferences", async () => {
  const view = fixture("windows", { showOtherWorkspaces: undefined });
  const checked = () => [...elements(view.body())].find((node) =>
    node.props.label === texts.showOtherWorkspaces && "checked" in node.props).props.checked;
  const unmount = await view.mount();
  try {
    assert.equal(checked(), false);
    view.change(texts.showOtherWorkspaces, true);
    view.fire(60);
    await settle();
    assert.equal(checked(), true);
    assert.deepEqual(view.calls, [{ showOtherWorkspaces: true }]);
    view.change(texts.showOtherWorkspaces, false);
    view.fire(60);
    await settle();
    assert.equal(checked(), false);
    assert.deepEqual(view.calls.at(-1), { showOtherWorkspaces: false });
  } finally { unmount(); }
});

test("one choice of three pictures preserves legacy modes and saves exclusive choices atomically", async () => {
  const modes = [
    [false, false, "visible"], [true, false, "automatic"],
    [false, true, "intelligent"], [true, true, "automatic"],
  ];
  for (const [autoHide, smartHide, selected] of modes) {
    const view = fixture("behavior", { autoHide, smartHide });
    const unmount = await view.mount();
    const selector = () => [...elements(view.body())].find((node) =>
      node.props.label === texts.dockHidingMode && "value" in node.props);
    try {
      assert.equal(selector().props.value, selected);
      assert.deepEqual(selector().props.options.map((option) => option.value), ["visible", "automatic", "intelligent"]);
      assert.deepEqual(view.calls, [], "opening Settings must not normalize saved preferences");
      const controls = [...elements(view.body())];
      assert.ok(!controls.some((node) => node.props.label === texts.dockHidingMode && "checked" in node.props));
      for (const mode of ["intelligent", "automatic", "visible"]) {
        view.change(texts.dockHidingMode, mode);
        view.fire(60);
        await settle();
        assert.equal(selector().props.value, mode);
        assert.deepEqual(view.calls.at(-1), { autoHide: mode === "automatic", smartHide: mode === "intelligent" });
        const html = renderToStaticMarkup(view.body());
        // One radio group, each mode drawn rather than described.
        assert.equal(html.match(/data-target="dock"/g)?.length, 3);
        assert.ok(html.includes(`checked="" value="${mode}"`));
      }
    } finally { unmount(); }
  }
});

test("reset selects the new intelligent default without changing pinned apps", async () => {
  const view = fixture("muelle", { autoHide: true, smartHide: false });
  const unmount = await view.mount();
  try {
    view.button(texts.resetButton);
    view.button(texts.resetConfirm);
    await settle();
    view.fire(60);
    await settle();
    assert.equal(view.calls.at(-1).autoHide, false);
    assert.equal(view.calls.at(-1).smartHide, true);
    assert.ok(!("pinned" in view.calls.at(-1)));
  } finally { unmount(); }
});

test("the mascot is Claude's crab unless another is chosen, and only while it is on", async () => {
  const picker = (view) => [...elements(view.body())].find((node) =>
    node.props.label === texts.mascotCharacter && "value" in node.props);
  const off = fixture("mascot", { mascot: false, mascotCharacter: undefined });
  const unmountOff = await off.mount();
  try {
    // Folded away (inert) while the mascot is off.
    const folded = [...elements(off.body())].find((node) =>
      node.props.label === texts.mascotCharacter && "open" in node.props);
    assert.equal(folded.props.open, false);
  } finally { unmountOff(); }
  const view = fixture("mascot", { mascot: true, mascotCharacter: undefined });
  const unmount = await view.mount();
  try {
    assert.equal(picker(view).props.value, "crab");
    assert.deepEqual(picker(view).props.options.map((option) => option.value), ["crab", "capybara", "olga"]);
    // The break reminder is off unless chosen.
    const reminder = [...elements(view.body())].find((node) =>
      node.props.label === texts.mascotBreak && "checked" in node.props);
    assert.equal(reminder.props.checked, false);
    const companion = [...elements(view.body())].find((node) =>
      node.props.label === texts.mascotAlwaysVisible && "checked" in node.props);
    // On by default, as in the dock.
    assert.equal(companion.props.checked, true);
    view.change(texts.mascotCharacter, "olga");
    view.change(texts.mascotAlwaysVisible, false);
    view.change(texts.mascotBreak, true);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ mascotCharacter: "olga", mascotAlwaysVisible: false, mascotBreakReminder: true }]);
  } finally { unmount(); }
});

test("mascot selections and reselects request one preview of the latest choice only", async () => {
  const view = fixture("mascot", { mascot: true, mascotCharacter: "crab" });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.mascotPreviews, [], "opening Settings must not play a preview");
    view.change(texts.mascotCharacter, "olga");
    view.change(texts.mascotCharacter, "capybara");
    view.fire(60); await settle();
    assert.deepEqual(view.calls, [{ mascotCharacter: "capybara" }]);
    assert.deepEqual(view.mascotPreviews, [true]);
    const picker = [...elements(view.body())].find((node) =>
      node.props.label === texts.mascotCharacter && "onReselect" in node.props);
    picker.props.onReselect("capybara");
    view.fire(60); await settle();
    assert.deepEqual(view.mascotPreviews, [true, true]);
    view.change(texts.mascotBreak, true);
    view.fire(60); await settle();
    assert.deepEqual(view.mascotPreviews, [true, true, false]);
  } finally { unmount(); }
});

test("a failed mascot save retries its preview with the newer selected character", async () => {
  let fail = true;
  const view = fixture("mascot", { mascot: true, mascotCharacter: "crab" }, async () => {
    if (fail) throw new Error("fixture write failure");
  });
  const unmount = await view.mount();
  try {
    view.change(texts.mascotCharacter, "olga");
    view.fire(60); await settle();
    fail = false;
    view.change(texts.mascotCharacter, "capybara");
    view.fire(60); await settle();
    assert.deepEqual(view.calls, [{ mascotCharacter: "olga" }, { mascotCharacter: "capybara" }]);
    assert.deepEqual(view.mascotPreviews, [true, true]);
  } finally { unmount(); }
});

test("menu bar visibility is one choice of three, like the dock's", async () => {
  const view = fixture("notch");
  const unmount = await view.mount();
  try {
    const select = [...elements(view.body())].find((node) =>
      node.props.label === texts.menuBarHidingMode && "value" in node.props);
    assert.equal(select.props.value, "visible");
    view.change(texts.menuBarHidingMode, "intelligent");
    view.change(texts.menuBarHidingMode, "automatic");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ menuBarAutoHide: true, menuBarSmartHide: false }]);
  } finally { unmount(); }
});

test("failed writes remain retryable and prevent closing until saved", async () => {
  let fail = true;
  const view = fixture("contents", {}, async () => { if (fail) throw new Error("disk busy"); });
  const unmount = await view.mount();
  try {
    view.change(texts.menuBarMusic, false);
    view.fire(60);
    await settle();
    assert.equal(await view.close(), true);
    assert.equal(view.calls.length, 2);
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.saveError));
    fail = false;
    assert.equal(await view.close(), false);
    assert.deepEqual(view.calls, Array(3).fill({ menuBarMusic: false }));
    assert.ok(!renderToStaticMarkup(view.body()).includes(texts.saveError));
  } finally { unmount(); }
});

test("a queued newer choice wins over an earlier failed write", async () => {
  let rejectFirst;
  const view = fixture("contents", {}, () => view.calls.length === 1
    ? new Promise((_, reject) => { rejectFirst = reject; }) : Promise.resolve());
  const unmount = await view.mount();
  try {
    view.change(texts.menuBarMusic, false);
    view.fire(60);
    await settle();
    view.change(texts.menuBarMusic, true);
    view.change(texts.aiUsage, false);
    view.fire(60);
    rejectFirst(new Error("disk busy"));
    await settle();
    assert.deepEqual(view.calls, [{ menuBarMusic: false }, { menuBarMusic: true, aiUsage: false }]);
    assert.equal(await view.close(), false);
    assert.equal(view.calls.length, 2, "the obsolete value must not be replayed on close");
  } finally { unmount(); }
});

test("confirming reset cancels its old confirmation timer", async () => {
  const view = fixture("muelle");
  const unmount = await view.mount();
  try {
    view.button(texts.resetButton);
    assert.equal([...view.timers.values()].filter((timer) => timer.delay === 4000).length, 1);
    view.button(texts.resetConfirm);
    assert.equal([...view.timers.values()].filter((timer) => timer.delay === 4000).length, 0);
    await settle();
    view.button(texts.resetButton);
    assert.equal([...view.timers.values()].filter((timer) => timer.delay === 4000).length, 1);
  } finally { unmount(); }
});

test("Dock display and edge distance choices save independently and allow 24px icons", async () => {
  const displays = [
    { id: "monitor-a", name: "Panel", width: 1920, height: 1080, primary: true },
    { id: "monitor-b", name: "External", width: 2560, height: 1440, primary: false },
  ];
  const view = fixture("dock", { dockMonitor: null, dockEdgeGap: 8 }, undefined, { displays });
  const cleanup = await view.mount();
  try {
    const html = renderToStaticMarkup(view.body());
    assert.ok(html.includes("External"));
    assert.ok(html.includes('min="24"'));
    view.change(texts.dockMonitor, "monitor-b");
    view.change(texts.dockEdgeGap, 32);
    view.change(texts.size, 24);
    view.fire(60); await settle();
    assert.deepEqual(view.calls, [{ dockMonitor: "monitor-b", dockEdgeGap: 32, iconSize: 24 }]);
    view.change(texts.dockMonitor, "");
    view.fire(60); await settle();
    assert.deepEqual(view.calls.at(-1), { dockMonitor: null });
  } finally { cleanup(); }
});

test("a disconnected Dock display stays selected and refreshes only on focus", async () => {
  let connected = [];
  let reads = 0;
  const view = fixture("dock", { dockMonitor: "monitor-b", dockEdgeGap: 8 }, undefined,
    { displays: () => { reads++; return connected; } });
  const cleanup = await view.mount();
  try {
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.dockMonitorDisconnected));
    connected = [{ id: "MONITOR-B", name: "External", width: 2560, height: 1440, primary: true }];
    await view.focus();
    const html = renderToStaticMarkup(view.body());
    assert.ok(!html.includes(texts.dockMonitorDisconnected));
    const select = [...elements(view.body())].find((node) => node.props.label === texts.dockMonitor && node.props.options);
    assert.equal(select?.props.value, "MONITOR-B");
    assert.deepEqual(view.calls, []);
    assert.equal(reads, 2);
    assert.equal(view.timers.size, 0);
  } finally { cleanup(); }
});

test("dock choices save only the selected preferences and preserve icon size", async () => {
  const view = fixture("items", { autoHide: true, iconSize: 64 });
  const unmount = await view.mount();
  try {
    view.change(texts.showStart, false);
    view.change(texts.pinExplorer, false);
    view.change(texts.showTrash, false);
    view.change(texts.showDownloads, false);
    view.tab("dock");
    view.change(texts.dockDensity, "compact");
    view.tab("behavior");
    view.change(texts.dockAutoHideSpeed, "fast");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ showStart: false, pinExplorer: false, showTrash: false, showDownloads: false,
      dockDensity: "compact", dockAutoHideSpeed: "fast" }]);
    assert.ok(renderToStaticMarkup(view.body()).includes('checked="" value="fast"'));
    view.tab("items");
    const controls = [...elements(view.body())];
    for (const label of [texts.showStart, texts.pinExplorer, texts.showTrash, texts.showDownloads]) {
      assert.equal(controls.find((node) => node.props.label === label && "checked" in node.props).props.checked, false);
    }
    view.tab("dock");
    assert.equal([...elements(view.body())].find((node) => node.props.label === texts.size && "value" in node.props).props.value, 64);
    assert.ok(renderToStaticMarkup(view.body()).includes('checked="" value="compact"'));
  } finally { unmount(); }
});

test("the start menu and its key are on until switched off", async () => {
  const view = fixture("start");
  const unmount = await view.mount();
  const checked = (label) => [...elements(view.body())]
    .find((node) => node.props.label === label && "checked" in node.props).props.checked;
  try {
    assert.equal(checked(texts.startMenu), true);
    assert.equal(checked(texts.startMenuKey), true);
    view.change(texts.startMenuKey, false);
    view.change(texts.startMenu, false);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ startMenuKey: false, startMenu: false }]);
  } finally { unmount(); }
});

test("the start menu opens by the dock until it is wanted in the center", async () => {
  const view = fixture("start");
  const unmount = await view.mount();
  const drawn = () => renderToStaticMarkup(view.render());
  const panel = (place) => new RegExp(`class="desktop-start" data-place="${place}"`);
  try {
    assert.match(renderToStaticMarkup(view.body()), /checked="" value="dock"/);
    assert.match(drawn(), panel("dock"));
    view.change(texts.startMenuPlace, "center");
    assert.match(renderToStaticMarkup(view.body()), /checked="" value="center"/);
    assert.match(drawn(), panel("center"));
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ startMenuPlace: "center" }]);
  } finally { unmount(); }
  // The words say where the dock is.
  for (const [dockPosition, words] of [["bottom", texts.startMenuAbove], ["left", texts.startMenuBeside], ["right", texts.startMenuBeside]]) {
    assert.ok(renderToStaticMarkup(fixture("start", { dockPosition }).body()).includes(words), dockPosition);
  }
});

test("returning to Settings reflects dock removals without overwriting local edits", async () => {
  let finishSave;
  const view = fixture("items", {}, () => new Promise((resolve) => { finishSave = resolve; }));
  const unmount = await view.mount();
  const checked = (label) => [...elements(view.body())]
    .find((node) => node.props.label === label && "checked" in node.props).props.checked;
  try {
    view.external({ showDownloads: false });
    assert.equal(checked(texts.showDownloads), true);
    await view.focus();
    assert.equal(checked(texts.showDownloads), false);
    view.change(texts.showDownloads, true);
    await view.focus(); // Flushes the unsaved change before requesting another snapshot.
    view.change(texts.showTrash, false);
    finishSave();
    await settle();
    assert.equal(checked(texts.showDownloads), true);
    assert.equal(checked(texts.showTrash), false);
    assert.deepEqual(view.calls, [{ showDownloads: true }]);
  } finally { unmount(); }
});

test("the glass picker offers frosted and liquid glass with previews and saves only the choice", async () => {
  {
    const view = fixture("glass");
    const picker = [...elements(view.body())].find((node) => node.props.label === texts.theme);
    assert.deepEqual(picker.props.options.map((option) => option.value), ["frosted", "liquidGlass"]);
    assert.ok(picker.props.options.every((option) => option.preview && option.label));
    // The automatic theme of older files is frosted glass in all but name.
    assert.equal(picker.props.value, "frosted");
    const modes = [...elements(view.body())].find((node) => node.props.label === texts.themeMode);
    assert.deepEqual(modes.props.options.map((option) => option.value), ["auto", "light", "dark"]);
    assert.ok(modes.props.options.every((option) => option.preview && option.label));
    assert.equal(modes.props.value, "auto");
  }
  const view = fixture("glass");
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.themes, [null], "automatic follows Windows");
    view.change(texts.theme, "liquidGlass");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ appearance: "liquidGlass" }]);
    for (const [old, glass] of [[undefined, "frosted"], ["light", "frosted"], ["dark", "frosted"], ["clear", "liquidGlass"]]) {
      const file = fixture("glass", { appearance: old });
      const picker = [...elements(file.body())].find((node) => node.props.label === texts.theme);
      assert.equal(picker.props.value, glass, String(old));
    }
  } finally { unmount(); }
});

test("only an explicit light or dark mode sets Settings' own window theme", async () => {
  for (const appearanceMode of [undefined, "auto", "light", "dark"]) {
    for (const appearance of ["frosted", "liquidGlass"]) {
      const view = fixture("glass", { appearance, appearanceMode });
      const unmount = await view.mount();
      try {
        const expected = appearanceMode === "light" || appearanceMode === "dark" ? appearanceMode : null;
        assert.deepEqual(view.themes, [expected], String(appearanceMode));
        assert.deepEqual(view.calls, [], "following Windows must not rewrite user preferences");
      } finally { unmount(); }
    }
  }
  const view = fixture("glass");
  const unmount = await view.mount();
  try {
    view.change(texts.themeMode, "dark");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ appearanceMode: "dark" }]);
  } finally { unmount(); }
});

test("the automatic mode previews both palettes and an explicit one only its own", () => {
  const view = fixture("glass", { appearance: "frosted" });
  const glasses = [...elements(view.body())].find((node) => node.props.label === texts.theme);
  const frosted = renderToStaticMarkup(glasses.props.options.find((option) => option.value === "frosted").preview);
  assert.equal((frosted.match(/data-glass="frosted"/g) ?? []).length, 2);
  assert.match(frosted, /data-half=""/);
  const modes = [...elements(view.body())].find((node) => node.props.label === texts.themeMode);
  for (const mode of ["light", "dark"]) {
    const html = renderToStaticMarkup(modes.props.options.find((option) => option.value === mode).preview);
    assert.equal((html.match(/data-glass="frosted"/g) ?? []).length, 1, mode);
    assert.doesNotMatch(html, /data-half=""/);
  }
});

test("Liquid Glass replaces Aurora and Clear, and transparency is a percentage the previews follow", async () => {
  // Each fixture installs its own timers: compare the previews before the one that saves.
  const preview = (transparency) => {
    const nodes = [...elements(fixture("glass", { transparency }).body())];
    const glasses = nodes.find((node) => node.props.label === texts.theme);
    return renderToStaticMarkup(glasses.props.options.find((option) => option.value === "frosted").preview);
  };
  assert.notEqual(preview(0), preview(100), "the previews show the chosen transparency");
  const view = fixture("glass", { appearanceMode: "light" });
  const picker = [...elements(view.body())].find((node) => node.props.label === texts.theme);
  assert.ok(!picker.props.options.some((option) => ["aurora", "clear", "auto", "light", "dark"].includes(option.value)));
  const liquid = renderToStaticMarkup(picker.props.options.find((option) => option.value === "liquidGlass").preview);
  assert.equal((liquid.match(/data-glass="liquidGlass"/g) ?? []).length, 1);
  const slider = [...elements(view.body())].find((node) => node.props.label === texts.transparency && "min" in node.props);
  assert.deepEqual([slider.props.value, slider.props.min, slider.props.max, slider.props.unit], [50, 0, 100, "%"]);
  const unmount = await view.mount();
  try {
    view.change(texts.transparency, 80);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ transparency: 80 }]);
  } finally { unmount(); }
});

test("the corner radius is one percentage for both glasses, macOS's by default, and the previews follow it", async () => {
  const radius = (dockCornerRadius) => {
    const nodes = [...elements(fixture("glass", { dockCornerRadius }).body())];
    const glasses = nodes.find((node) => node.props.label === texts.theme);
    return glasses.props.options.map((option) => renderToStaticMarkup(option.preview).match(/--radius:([\d.]+)px/)?.[1]);
  };
  assert.deepEqual(radius(undefined), ["4.50", "4.50"], "frosted and liquid share the default");
  assert.deepEqual(radius(100), ["7.50", "7.50"]);
  const view = fixture("glass");
  const slider = [...elements(view.body())].find((node) => node.props.label === texts.cornerRadius && "min" in node.props);
  assert.deepEqual([slider.props.value, slider.props.min, slider.props.max, slider.props.unit], [60, 0, 100, "%"]);
  const unmount = await view.mount();
  try {
    view.change(texts.cornerRadius, 35);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls, [{ dockCornerRadius: 35 }]);
  } finally { unmount(); }
});

test("the menu bar shares the dock theme until given its own, which saves on its own key", async () => {
  {
    const view = fixture("glass", { appearance: "liquidGlass", menuBarAppearance: undefined });
    const nodes = [...elements(view.body())];
    const same = nodes.find((node) => node.props.label === texts.menuBarThemeSame && "checked" in node.props);
    assert.equal(same.props.checked, true);
    const second = nodes.find((node) => node.props.label === texts.menuBarTheme && node.props.options);
    assert.equal(second.props.value, "liquidGlass", "the closed picker shows the dock's theme");
    const row = nodes.find((node) => node.props.label === texts.menuBarTheme && "open" in node.props);
    assert.equal(row.props.open, false);
  }

  const view = fixture("glass", { appearance: "liquidGlass", menuBarAppearance: null });
  const unmount = await view.mount();
  try {
    view.change(texts.menuBarThemeSame, false);
    view.fire(60);
    await settle();
    // Starts from the dock's theme: nothing changes until another is picked.
    assert.deepEqual(view.calls, [{ menuBarAppearance: "liquidGlass" }]);
    const nodes = [...elements(view.body())];
    assert.ok(nodes.find((node) => node.props.label === texts.themeDock && node.props.options));
    assert.equal(nodes.find((node) => node.props.label === texts.menuBarTheme && "open" in node.props).props.open, true);
    view.change(texts.menuBarTheme, "dark");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls.at(-1), { menuBarAppearance: "dark" });
    // The dock's picker still saves only the dock's theme.
    view.change(texts.themeDock, "light");
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls.at(-1), { appearance: "light" });
    view.change(texts.menuBarThemeSame, true);
    view.fire(60);
    await settle();
    assert.deepEqual(view.calls.at(-1), { menuBarAppearance: null });
  } finally { unmount(); }
});

test("the alert bounce and the preview close button are always on, with no switch left", () => {
  for (const section of ["dock", "behavior", "windows"]) for (const old of [false, true]) {
    const html = renderToStaticMarkup(fixture(section, { notificationBounce: old, showPreviewCloseButton: old }).body());
    assert.doesNotMatch(html, /Bounce icon on alert|close button on previews/i);
  }
});


test("every text is filled in", () => {
  for (const [key, text] of Object.entries(texts)) {
    for (const words of [text].flat()) assert.ok(typeof words === "string" && words.trim(), key);
  }
});


test("weather navigation reaches its controls in new and already open Settings without enabling a disabled preference", async () => {
  for (const initial of [false, true]) {
    const view = fixture("glass", { weather: false }, undefined, { settingsTarget: initial ? "weather" : null });
    const unmount = await view.mount();
    try {
      if (!initial) await view.weatherTarget();
      assert.equal(view.title(), texts.weatherTitle);
      assert.deepEqual([...elements(view.body())].filter((node) => "hidden" in node.props).map((node) => node.props.hidden), [false]);
      assert.ok(renderToStaticMarkup(view.body()).includes(texts.weatherShow));
      assert.deepEqual(view.calls, []);
    } finally { unmount(); }
  }
});

test("enabled-by-default weather obtains its first automatic fix once without timers", async () => {
  const fix = { latitudeE2: -1363, longitudeE2: -7288, updatedAt: Math.floor(Date.now()/1000) };
  const city = { label: "Abancay", latitudeE2: fix.latitudeE2, longitudeE2: fix.longitudeE2 };
  const view = fixture("weather-card", { weather: true }, undefined, { locateWeather: async () => ({ ...fix, city }) });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, ["locate"]);
    assert.deepEqual(view.calls, [{ weatherLocation: fix, weatherAutoCity: city }]);
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});

test("weather waits for a foreground window before requesting its first location", async () => {
  const previousDocument = globalThis.document;
  let focused = false;
  globalThis.document = { hasFocus: () => focused };
  const fix = { latitudeE2: -1363, longitudeE2: -7288, updatedAt: Math.floor(Date.now()/1000) };
  const view = fixture("weather-card", { weather: true }, undefined, { locateWeather: async () => fix });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, []);
    focused = true;
    await view.focus();
    await view.focus();
    assert.deepEqual(view.weatherCalls, ["locate"]);
    assert.deepEqual(view.calls, [{ weatherLocation: fix, weatherAutoCity: null }]);
    assert.equal(view.timers.size, 0);
  } finally {
    unmount();
    if (previousDocument === undefined) delete globalThis.document;
    else globalThis.document = previousDocument;
  }
});

test("a location read blocked by initial focus retries on focus but never repeats denied consent", async () => {
  let attempts = 0;
  const view = fixture("weather-card", { weather: true }, undefined, { locateWeather: async () => { throw ++attempts === 1 ? "focus" : "denied"; } });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, ["locate"]);
    await view.focus();
    assert.deepEqual(view.weatherCalls, ["locate", "locate"]);
    await view.focus();
    assert.equal(attempts, 2);
    assert.equal(view.timers.size, 0);
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.weatherDenied));
  } finally { unmount(); }
});

test("disabled weather ignores a late location after disabling", async () => {
  let resolve;
  const view = fixture("weather-card", {}, undefined, { locateWeather: () => new Promise((done) => { resolve = done; }) });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, []);
    assert.equal(view.timers.size, 0);
    view.change(texts.weatherShow, true);
    assert.deepEqual(view.weatherCalls, ["locate"]);
    view.change(texts.weatherShow, false);
    resolve({ latitudeE2: 3872, longitudeE2: -914, updatedAt: 123 });
    await settle();
    assert.deepEqual(view.calls, [{ weather: true }, { weather: false, weatherLocation: null, weatherAutoCity: null }]);
    assert.deepEqual(view.weatherCalls, ["locate", "cancel"]);
  } finally { unmount(); }
});

test("quick weather off/on serializes location prompts and keeps only the latest fix", async () => {
  const resolvers = [];
  const view = fixture("weather-card", {}, undefined, { locateWeather: () => new Promise((done) => resolvers.push(done)) });
  const unmount = await view.mount();
  try {
    view.change(texts.weatherShow, true);
    view.change(texts.weatherShow, false);
    view.change(texts.weatherShow, true);
    assert.equal(resolvers.length, 1);
    resolvers[0]({ latitudeE2: 100, longitudeE2: 100, updatedAt: 123 });
    await settle();
    assert.equal(resolvers.length, 2);
    const latest = { latitudeE2: 3872, longitudeE2: -914, updatedAt: Math.floor(Date.now()/1000) };
    resolvers[1](latest);
    await settle();
    assert.deepEqual(view.calls.at(-1), { weatherLocation: latest, weatherAutoCity: null });
    assert.ok(!view.calls.some((patch) => patch.weatherLocation?.latitudeE2 === 100));
  } finally { unmount(); }
});

test("weather permission denial has recovery controls and never invents a location", async () => {
  const view = fixture("weather-card", {}, undefined, { locateWeather: async () => { throw "denied"; } });
  const unmount = await view.mount();
  try {
    view.change(texts.weatherShow, true);
    await settle();
    assert.deepEqual(view.calls.at(-1), { weatherLocation: null, weatherAutoCity: null });
    const html = renderToStaticMarkup(view.body());
    assert.ok(html.includes(texts.weatherDenied));
    view.button(texts.weatherLocationPrivacy);
    await settle();
    assert.deepEqual(view.weatherCalls, ["locate", "privacy"]);
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});

test("fresh weather locations are reused and old fixes refresh only while Settings is open", async () => {
  const now = Math.floor(Date.now()/1000);
  for (const age of [0, 7*3600]) {
    const location = { latitudeE2: 3872, longitudeE2: -914, updatedAt: now-age };
    const view = fixture("weather-card", { weather: true, weatherLocation: location,
      weatherAutoCity: { label: "Lisboa", latitudeE2: 3872, longitudeE2: -914 } }, undefined,
      { locateWeather: async () => ({ ...location, updatedAt: now }) });
    const unmount = await view.mount();
    try {
      assert.deepEqual(view.weatherCalls, age ? ["locate"] : []);
      assert.equal(view.timers.size, 0);
    } finally { unmount(); }
  }
});


test("manual weather searches only on submit, saves a city and reuses the automatic fix", async () => {
  const city = { label: "Lima, Perú", latitudeE2: -1205, longitudeE2: -7704 };
  const fix = { latitudeE2: 3872, longitudeE2: -914, updatedAt: Math.floor(Date.now()/1000) };
  let finish;
  const view = fixture("weather-card", { weather: true, weatherLocationMode: "city", weatherLocation: fix }, undefined,
    { searchCities: () => new Promise((done) => { finish = done; }) });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, []);
    view.input(texts.weatherCity, "Lima");
    assert.deepEqual(view.weatherCalls, [], "typing must never perform HTTP");
    view.submit(); view.submit();
    assert.deepEqual(view.weatherCalls, [{ search: "Lima" }]);
    finish([city]); await settle();
    view.button(city.label);
    assert.deepEqual(view.calls.at(-1), { weatherCity: city });
    view.change(texts.weatherLocation, "auto");
    assert.deepEqual(view.calls.at(-1), { weatherLocationMode: "auto" });
    assert.equal(view.weatherCalls.length, 1, "fresh automatic fix needs no new permission request");
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});

test("changing weather mode ignores late Windows fixes and city search responses", async () => {
  let locate, search;
  const view = fixture("weather-card", {}, undefined, {
    locateWeather: () => new Promise((done) => { locate = done; }),
    searchCities: () => new Promise((done) => { search = done; }),
  });
  const unmount = await view.mount();
  try {
    view.change(texts.weatherShow, true);
    view.change(texts.weatherLocation, "city");
    locate({ latitudeE2: 100, longitudeE2: 100, updatedAt: 123 });
    await settle();
    assert.ok(!view.calls.some((patch) => patch.weatherLocation));
    view.input(texts.weatherCity, "Paris"); view.submit();
    view.change(texts.weatherShow, false);
    search([{ label: "Paris, France", latitudeE2: 4886, longitudeE2: 235 }]);
    await settle();
    assert.ok(!renderToStaticMarkup(view.body()).includes("Paris, France"));
    assert.ok(!view.calls.some((patch) => patch.weatherCity));
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});

test("city search shows empty results, ignores edited queries and stays off on mount", async () => {
  let resolve;
  const view = fixture("weather-card", { weather: true, weatherLocationMode: "city" }, undefined,
    { searchCities: () => new Promise((done) => { resolve = done; }) });
  const unmount = await view.mount();
  try {
    view.input(texts.weatherCity, "A"); view.submit();
    assert.deepEqual(view.weatherCalls, []);
    view.input(texts.weatherCity, "Paris"); view.submit();
    view.input(texts.weatherCity, "Lima");
    resolve([{ label: "Paris, France", latitudeE2: 4886, longitudeE2: 235 }]); await settle();
    assert.ok(!renderToStaticMarkup(view.body()).includes("Paris, France"));
    view.submit(); resolve([]); await settle();
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.weatherNoCities));
  } finally { unmount(); }
});


test("city search can retry after a network failure without changing the saved city", async () => {
  const saved = { label: "Lima, Perú", latitudeE2: -1205, longitudeE2: -7704 };
  let attempts = 0;
  const view = fixture("weather-card", { weather: true, weatherLocationMode: "city", weatherCity: saved }, undefined,
    { searchCities: async () => { if (++attempts === 1) throw "unavailable"; return []; } });
  const unmount = await view.mount();
  try {
    view.input(texts.weatherCity, "Paris"); view.submit(); await settle();
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.weatherSearchError));
    view.submit(); await settle();
    assert.equal(attempts, 2);
    assert.ok(renderToStaticMarkup(view.body()).includes(texts.weatherNoCities));
    assert.deepEqual(view.calls, []);
  } finally { unmount(); }
});


test("automatic weather saves and displays the resolved city without the removed helper/footer", async () => {
  const city = { label: "Lima", latitudeE2: -1205, longitudeE2: -7704 };
  const fix = { latitudeE2: city.latitudeE2, longitudeE2: city.longitudeE2, updatedAt: Math.floor(Date.now()/1000) };
  const view = fixture("weather-card", {}, undefined, { locateWeather: async () => ({ ...fix, city }) });
  const unmount = await view.mount();
  try {
    view.change(texts.weatherShow, true); await settle();
    assert.deepEqual(view.calls.at(-1), { weatherLocation: fix, weatherAutoCity: city });
    const html = renderToStaticMarkup(view.body());
    assert.ok(html.includes("Lima"));
    assert.ok(!html.includes(texts.weatherLocationSaved));
    assert.ok(!html.includes(texts.weatherAttribution));
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});

test("old automatic fixes without city names are resolved once and failures keep valid weather", async () => {
  const fix = { latitudeE2: 3872, longitudeE2: -914, updatedAt: Math.floor(Date.now()/1000) };
  const view = fixture("weather-card", { weather: true, weatherLocation: fix }, undefined,
    { locateWeather: async () => ({ ...fix, city: null }) });
  const unmount = await view.mount();
  try {
    assert.deepEqual(view.weatherCalls, ["locate"]);
    assert.deepEqual(view.calls.at(-1), { weatherLocation: fix, weatherAutoCity: null });
    view.render();
    assert.equal(view.weatherCalls.length, 1);
    assert.equal(view.timers.size, 0);
  } finally { unmount(); }
});
