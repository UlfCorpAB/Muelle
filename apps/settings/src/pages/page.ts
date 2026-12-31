import type { ReactElement, ReactNode } from "react";
import type { AudioOutput, Config, SpotifyStatus, WindowsPreferences } from "../config";

/** What a setting says of itself. Search reads it, so a page describes nothing twice. */
export interface SettingProps {
  label?: string;
  hint?: string;
  options?: readonly { label: string; hint?: string; detail?: string }[];
  /** False while it is folded away, because what it hangs on is off. */
  open?: boolean;
  children?: ReactNode;
}

export type Setting = ReactElement<SettingProps>;

/** A page: its cards from top to bottom, each a list of settings with a key. */
export type Cards = readonly (readonly Setting[])[];

/**
 * What every page gets. Pages are plain functions of it, without state of
 * their own: `App` keeps the settings and saves them.
 */
export interface Page {
  config: Config;
  update: (patch: Partial<Config>, previewMascot?: boolean) => void;
  /** The desktop's wallpaper, for the pictures. */
  wallpaper: string | null;
  /** The gallery has put another one on the desktop. */
  onWallpaper: (image: string) => void;
  displays: WindowsPreferences["displays"];
  /** Whether Windows' own animations are on. */
  animations: boolean;
  /** Speakers and headphones; null while they are read. */
  outputs: AudioOutput[] | null;
  spotify: SpotifyStatus | "waiting" | "failed" | null;
  onConnectSpotify: () => void;
  onDisconnectSpotify: () => void;
  onChooseFolder: () => void;
  onChooseClockTarget: () => void;
  autostart: boolean;
  onAutostart: (enabled: boolean) => void;
  /** This version, and the button that checks for another or installs it. */
  version: { hint: string; action: ReactNode };
  confirmingReset: boolean;
  onReset: () => void;
  onProject: () => void;
  projectError: boolean;
}
