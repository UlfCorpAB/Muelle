import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  type AppearanceMode,
  type AudioOutput,
  type Config,
  type SpotifyStatus,
  type UpdateInfo,
  type WindowsPreferences,
  checkUpdate,
  connectSpotify,
  defaultConfig,
  disconnectSpotify,
  getAutostart,
  installUpdate,
  loadAudioOutputs,
  loadConfig,
  loadSpotifyStatus,
  loadWallpaperPreview,
  loadWindowsPreferences,
  openReleaseNotes,
  openRepository,
  pickClockTarget,
  pickFolder,
  saveConfig,
  showClockLooks,
  setAutostart,
  takeSettingsTarget,
} from "./config";
import { Card } from "./controls";
import { Desktop } from "./Desktop";
import { type Texts, texts as t } from "./i18n";
import { PAGES } from "./pages";
import type { Page } from "./pages/page";
import { find, matches } from "./search";
import { type PartId, type TopicId, TOPIC_IDS, TOPICS, placeOf, topicOf } from "./topics";
import { UpdateBanner } from "./UpdateBanner";
import { TopicIcon } from "./icons";
import { WeatherSettings } from "./WeatherSettings";

type UpdateState =
  | { kind: "off" }
  | { kind: "checking" }
  | { kind: "current" }
  | { kind: "available"; info: UpdateInfo }
  | { kind: "installing"; info: UpdateInfo; progress: number | null }
  | { kind: "installFailed"; info: UpdateInfo }
  | { kind: "error" };

const toUpdateState = (found: UpdateInfo | null): UpdateState =>
  found ? { kind: "available", info: found } : { kind: "current" };

/** An update is waiting for the user: the banner and the badge show. */
const pendingUpdate = (state: UpdateState): UpdateInfo | null =>
  state.kind === "available" || state.kind === "installing" || state.kind === "installFailed"
    ? state.info
    : null;

interface ProgressEvent {
  downloaded: number;
  total: number | null;
}

/** Dragging a slider saves at most this often; the dock redraws on each save. */
const SAVE_DELAY_MS = 60;
/** How long the reset button stays armed after the first click. */
const RESET_CONFIRM_MS = 4000;
/** What search finds the weather's settings by. */
const WEATHER_WORDS = [t.weatherTitle, t.weatherShow, t.weatherHint, t.weatherLocation, t.weatherCity, t.weatherUpdateLocation].join(" ");

export function App() {
  const [config, setConfig] = useState<Config | null>(null);
  const [autostart, setAutostartState] = useState(false);
  const [windowsPreferences, setWindowsPreferences] = useState<WindowsPreferences | null>(null);
  /** Speakers and headphones for the player's output menu; null while read. */
  const [audioOutputs, setAudioOutputs] = useState<AudioOutput[] | null>(null);
  /** The Spotify connection for the player's artist link; null while read. */
  const [spotify, setSpotify] = useState<SpotifyStatus | "waiting" | "failed" | null>(null);
  // Keep the animation notice from flashing while the initial system read is pending.
  const animations = windowsPreferences?.animations ?? true;
  const [part, setPart] = useState<PartId>("dock");
  /** The tab each topic was left on. */
  const [tabs, setTabs] = useState<Partial<Record<TopicId, PartId>>>({});
  const [query, setQuery] = useState("");
  const [failed, setFailed] = useState(false);
  const [version, setVersion] = useState("");
  const [updateState, setUpdateState] = useState<UpdateState>({ kind: "checking" });
  const [confirmingReset, setConfirmingReset] = useState(false);
  const [projectError, setProjectError] = useState(false);
  const [wallpaper, setWallpaper] = useState<string | null>(null);
  const wallpaperRevision = useRef(0);
  /** "Later" hides the banner until Settings is opened again. */
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const pending = useRef<Partial<Config> | null>(null);
  const pendingMascotPreview = useRef(false);
  const writes = useRef(Promise.resolve(true));
  const timer = useRef<number | undefined>(undefined);
  const resetTimer = useRef<number | undefined>(undefined);
  const body = useRef<HTMLDivElement>(null);
  const searchField = useRef<HTMLInputElement>(null);

  const go = useCallback((next: PartId) => {
    setPart(next);
    setTabs((current) => ({ ...current, [topicOf(next)]: next }));
    setQuery("");
  }, []);

  const flushSettings = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    if (pending.current) {
      writes.current = writes.current.then(async () => {
        // Take the patch when its turn starts. A failed earlier write can then
        // rejoin the queue without overwriting a newer choice for the same key.
        const latest = pending.current;
        if (!latest) return true;
        pending.current = null;
        const previewMascot = pendingMascotPreview.current;
        pendingMascotPreview.current = false;
        try {
          await saveConfig(latest, previewMascot);
          setFailed(false);
          return true;
        } catch {
          const newerMascotChoice = pending.current && "mascotCharacter" in pending.current;
          pending.current = Object.assign({}, latest, pending.current);
          if (!newerMascotChoice) pendingMascotPreview.current ||= previewMascot;
          setFailed(true);
          return false;
        }
      });
    }
    return writes.current;
  }, []);

  useEffect(() => {
    let alive = true;
    let focusRead = 0;
    const readWindowsPreferences = () => {
      loadWindowsPreferences()
        .then((values) => { if (alive) setWindowsPreferences(values); })
        .catch(() => { });
      // Read again on focus too, so a device plugged in meanwhile shows.
      loadAudioOutputs()
        .then((values) => { if (alive) setAudioOutputs(values); })
        .catch(() => { if (alive) setAudioOutputs([]); });
      // Back from the browser while Spotify's approval page is open: keep
      // waiting for it, and keep a failure shown until it is tried again.
      loadSpotifyStatus()
        .then((status) => {
          if (alive) setSpotify((shown) => shown === "waiting" || shown === "failed" && status !== "connected" ? shown : status);
        })
        .catch(() => { if (alive) setSpotify((shown) => shown ?? "disconnected"); });
    };
    const refreshOnFocus = async () => {
      const read = ++focusRead;
      readWindowsPreferences();
      const queued = flushSettings();
      if (!await queued || !alive || pending.current || writes.current !== queued) return;
      const loaded = await loadConfig();
      // A dock menu may have hidden an item. Never replace a newer local edit
      // or a newer focus read with an older snapshot from the native bridge.
      if (alive && read === focusRead && !pending.current && writes.current === queued) {
        setConfig(loaded);
      }
    };
    const refreshWallpaper = () => {
      const read = ++wallpaperRevision.current;
      loadWallpaperPreview().then((image) => {
        if (alive && read === wallpaperRevision.current) setWallpaper(image);
      });
    };
    const onFocus = () => { refreshWallpaper(); readTarget(); void refreshOnFocus().catch(() => { }); };
    readWindowsPreferences();
    refreshWallpaper();
    // Instead of the browser's own search in the page.
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key.toLowerCase() === "f") {
        event.preventDefault();
        searchField.current?.select();
      }
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("keydown", onKeyDown);
    Promise.all([loadConfig(), getAutostart()])
      .then(([loaded, starts]) => {
        if (!alive) return;
        setConfig(loaded);
        setAutostartState(starts);
        // The only network access in Muelle, and the user can turn it off.
        if (!loaded.checkUpdates) {
          setUpdateState({ kind: "off" });
          return;
        }
        checkUpdate()
          .then((found) => alive && setUpdateState(toUpdateState(found)))
          .catch(() => alive && setUpdateState({ kind: "error" }));
      })
      .catch(() => alive && setFailed(true));
    getVersion()
      .then((current) => alive && setVersion(current))
      .catch(() => { });
    const progress = listen<ProgressEvent>("update-progress", ({ payload }) => {
      const share = payload.total ? Math.min(payload.downloaded / payload.total, 1) : null;
      setUpdateState((state) => (state.kind === "installing" ? { ...state, progress: share } : state));
    });
    const readTarget = () => {
      void takeSettingsTarget().then((target) => {
        if (alive && target === "weather") go("weather");
      }).catch(() => { });
    };
    // Subscribe before consuming the initial target; the native one-shot state
    // retains requests made before this webview finished loading.
    const navigation = listen("settings-navigation", readTarget).then((unlisten) => {
      if (alive) readTarget();
      return unlisten;
    }).catch(() => {
      if (alive) readTarget();
      return () => { };
    });
    let closing = false;
    const close = getCurrentWindow().onCloseRequested(async (event) => {
      if (!alive || closing) {
        event.preventDefault();
        return;
      }
      closing = true;
      // A change can be buffered or queued while an earlier write finishes.
      let drained: Promise<boolean>;
      do {
        drained = flushSettings();
        if (!await drained) {
          event.preventDefault();
          closing = false;
          return;
        }
      } while (pending.current || writes.current !== drained);
    });
    return () => {
      alive = false;
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("keydown", onKeyDown);
      window.clearTimeout(timer.current);
      timer.current = undefined;
      window.clearTimeout(resetTimer.current);
      progress.then((unlisten) => unlisten()).catch(() => { });
      navigation.then((unlisten) => unlisten()).catch(() => { });
      close.then((unlisten) => unlisten()).catch(() => { });
    };
  }, [flushSettings, go]);

  const searching = query.trim() !== "";
  useEffect(() => { body.current?.scrollTo(0, 0); }, [part, searching]);

  // Shows the change at once and saves the latest value shortly after, so a
  // slider drag does not write the file on every pixel. A wait that is under way
  // goes on: begun anew by every move, nothing would be saved during a drag.
  const update = useCallback((patch: Partial<Config>, previewMascot = false) => {
    setConfig((current) => {
      if (!current) return current;
      const next = { ...current, ...patch };
      if (next.magnifiedSize < next.iconSize) next.magnifiedSize = next.iconSize;
      return next;
    });
    pending.current = { ...pending.current, ...patch };
    if ("mascotCharacter" in patch) pendingMascotPreview.current = previewMascot;
    if ("lockClockWeight" in patch || "lockClockTranslucency" in patch) {
      // The clock follows its sliders without waiting for that. If it cannot, it
      // changes once it is saved.
      showClockLooks(patch.lockClockWeight, patch.lockClockTranslucency).catch(() => { });
    }
    timer.current ??= window.setTimeout(() => void flushSettings(), SAVE_DELAY_MS);
  }, [flushSettings]);

  const changeAutostart = useCallback((enabled: boolean) => {
    setAutostartState(enabled);
    setAutostart(enabled).catch(() => {
      setAutostartState(!enabled);
      setFailed(true);
    });
  }, []);

  const recheck = useCallback(() => {
    setUpdateState({ kind: "checking" });
    checkUpdate()
      .then((found) => setUpdateState(toUpdateState(found)))
      .catch(() => setUpdateState({ kind: "error" }));
  }, []);

  const install = useCallback((info: UpdateInfo) => {
    setUpdateState({ kind: "installing", info, progress: null });
    // On success the installer replaces this app and this process exits.
    installUpdate().catch(() => setUpdateState({ kind: "installFailed", info }));
  }, []);

  const showNotes = useCallback((info: UpdateInfo) => {
    if (info.notes) openReleaseNotes(info.notes).catch(() => { });
  }, []);

  const showProject = useCallback(() => {
    openRepository().then(() => setProjectError(false)).catch(() => setProjectError(true));
  }, []);

  // Two clicks: the first arms the button, the second resets. Pinned and
  // recent apps stay; they belong to the user, not to the settings.
  const reset = useCallback(() => {
    if (!confirmingReset) {
      setConfirmingReset(true);
      resetTimer.current = window.setTimeout(() => setConfirmingReset(false), RESET_CONFIRM_MS);
      return;
    }
    window.clearTimeout(resetTimer.current);
    setConfirmingReset(false);
    defaultConfig()
      .then(({ pinned: _pinned, recent: _recent, shortcutsFolder: _folder, ...defaults }) =>
        update(defaults),
      )
      .catch(() => setFailed(true));
  }, [confirmingReset, update]);

  const appearanceMode = config?.appearanceMode ?? "auto";
  useEffect(() => {
    getCurrentWindow().setTheme(windowTheme(appearanceMode)).catch(() => { });
  }, [appearanceMode]);

  if (!config) return <div className="window" />;
  const chooseFolder = () => {
    pickFolder(config.shortcutsFolder)
      .then((folder) => folder && update({ shortcutsFolder: folder }))
      .catch(() => setFailed(true));
  };
  const connectSpotifyAccount = () => {
    setSpotify("waiting");
    connectSpotify().then(setSpotify).catch(() => setSpotify("failed"));
  };
  const disconnectSpotifyAccount = () => {
    disconnectSpotify().then(() => setSpotify("disconnected")).catch(() => setFailed(true));
  };
  const chooseClockTarget = () => {
    pickClockTarget(config.menuBarClockTarget ?? null, t.clockTargetApps, t.clockTargetAllFiles)
      .then((target) => target && update({ menuBarClockTarget: target }))
      .catch(() => setFailed(true));
  };
  const appWindow = getCurrentWindow();
  const waiting = pendingUpdate(updateState);
  // An update the user asked for keeps its banner even after "Later".
  const showBanner =
    waiting !== null && (!bannerDismissed || updateState.kind !== "available");

  const topic = topicOf(part);
  const open = (id: TopicId) => go(tabs[id] ?? id);
  const page: Page = {
    config, update, wallpaper, animations, autostart, spotify, confirmingReset, projectError,
    displays: windowsPreferences?.displays ?? [],
    outputs: audioOutputs,
    onWallpaper: (image) => {
      wallpaperRevision.current += 1;
      setWallpaper(image);
    },
    onConnectSpotify: connectSpotifyAccount,
    onDisconnectSpotify: disconnectSpotifyAccount,
    onChooseFolder: chooseFolder,
    onChooseClockTarget: chooseClockTarget,
    onAutostart: changeAutostart,
    version: {
      hint: updateHint(t, updateState, version),
      action: waiting && updateState.kind !== "installing" ? (
        <button type="button" className="push push-primary" onClick={() => install(waiting)}>{t.updatesInstall}</button>
      ) : (
        <button type="button" className="push" disabled={updateState.kind === "checking" || updateState.kind === "installing"}
          onClick={recheck}>
          {t.updatesCheck}
        </button>
      ),
    },
    onReset: reset,
    onProject: showProject,
  };
  const found = searching ? find(query, (id) => PAGES[id](page)) : null;
  const showWeather = found ? matches(query, WEATHER_WORDS) : part === "weather";

  return (
    <div className="window">
      <aside className="sidebar" data-tauri-drag-region>
        <div className="traffic">
          <button
            type="button"
            className="light light-close"
            aria-label={t.close}
            onClick={() => appWindow.close()}
          >
            <svg viewBox="0 0 12 12" className="light-icon" aria-hidden="true">
              <path
                d="M 3.5 3.5 L 8.5 8.5 M 8.5 3.5 L 3.5 8.5"
                stroke="#4c0002"
                strokeWidth="1.2"
                strokeLinecap="round"
              />
            </svg>
          </button>
          <button
            type="button"
            className="light light-minimize"
            aria-label={t.minimize}
            onClick={() => appWindow.minimize()}
          >
            <svg viewBox="0 0 12 12" className="light-icon" aria-hidden="true">
              <path
                d="M 2.5 6 L 9.5 6"
                stroke="#995700"
                strokeWidth="1.3"
                strokeLinecap="round"
              />
            </svg>
          </button>
          <button
            type="button"
            className="light light-zoom"
            aria-label={t.zoom}
            onClick={() => appWindow.toggleMaximize()}
          >
            <svg viewBox="0 0 12 12" className="light-icon" aria-hidden="true">
              <path
                d="M 9.5 2.5 L 9.5 6.5 L 5.5 2.5 Z M 2.5 9.5 L 2.5 5.5 L 6.5 9.5 Z"
                fill="#006500"
              />
            </svg>
          </button>
        </div>
        <Desktop config={config} wallpaper={wallpaper} topic={searching ? null : topic} onPick={open} />
        <nav className="topics" aria-label={t.topics}>
          {TOPIC_IDS.map((id) => (
            <button
              type="button"
              key={id}
              className="topic"
              aria-current={!searching && id === topic ? "page" : undefined}
              onClick={() => open(id)}
            >
              <TopicIcon topic={id} />
              <span className="topic-name">{TOPICS[id].name}</span>
              {id === "muelle" && waiting ? <span className="nav-badge" role="img" aria-label={t.updateBadge}>1</span> : null}
            </button>
          ))}
        </nav>
        <label className="search">
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6.5" /><path d="m15.5 15.5 5 5" /></svg>
          <input ref={searchField} type="search" placeholder={t.search} aria-label={t.searchLabel} value={query}
            onChange={(event) => setQuery(event.target.value)} />
        </label>
      </aside>

      <main className="content">
        <header className="content-title" data-tauri-drag-region>
          {searching ? t.search : TOPICS[topic].name}
        </header>
        {!searching && TOPICS[topic].tabs ? (
          <nav className="tabs" aria-label={TOPICS[topic].name}>
            {TOPICS[topic].tabs.map(([id, name]) => (
              <button type="button" key={id} className="tab" aria-current={id === part ? "true" : undefined} onClick={() => go(id)}>
                {name}
              </button>
            ))}
          </nav>
        ) : null}
        {showBanner && waiting ? (
          <UpdateBanner
            t={t}
            info={waiting}
            progress={updateState.kind === "installing" ? updateState.progress : null}
            installing={updateState.kind === "installing"}
            failed={updateState.kind === "installFailed"}
            onInstall={() => install(waiting)}
            onLater={() => setBannerDismissed(true)}
            onNotes={() => showNotes(waiting)}
          />
        ) : null}
        <div className="content-body" ref={body}>
          {failed ? <p className="error" role="alert">{t.saveError}</p> : null}
          {found ? found.map(({ part: place, settings }) => (
            <section key={`found-${place}`}>
              <button type="button" className="place" onClick={() => go(place)}>{placeOf(place)}</button>
              <Card>{settings}</Card>
            </section>
          )) : <div key={part}>{PAGES[part](page).map((card, index) => card.length ? <Card key={index}>{card}</Card> : null)}</div>}
          {/* Always here, so that it refreshes the location whatever shows. */}
          <div hidden={!showWeather}>
            {found ? <button type="button" className="place" onClick={() => go("weather")}>{placeOf("weather")}</button> : null}
            <Card><WeatherSettings config={config} texts={t} onChange={update} /></Card>
          </div>
          {found && !found.length && !showWeather ? <p className="none">{t.searchNone}</p> : null}
        </div>
      </main>
    </div>
  );
}

function updateHint(t: Texts, state: UpdateState, version: string): string {
  switch (state.kind) {
    case "off":
      return t.updatesOff.replace("{version}", version);
    case "checking":
      return t.updatesChecking;
    case "current":
      return t.updatesCurrent.replace("{version}", version);
    case "available":
      return t.updatesAvailable.replace("{version}", state.info.version);
    case "installing":
      return t.updatesInstalling;
    case "installFailed":
      return t.updateInstallError;
    case "error":
      return t.updatesError;
  }
}

/** An explicit light or dark mode sets this window's too; automatic follows Windows. */
const windowTheme = (mode: AppearanceMode) =>
  mode === "light" || mode === "dark" ? mode : null;
