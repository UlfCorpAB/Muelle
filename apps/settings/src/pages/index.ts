import type { PartId } from "../topics";
import { clockNumerals, clockPlacement, clockStyle } from "./clocks";
import { dockBehavior, dockItems, dockLook } from "./dock";
import { glass } from "./glass";
import { mascot } from "./mascot";
import { muelle } from "./muelle";
import { music } from "./music";
import { notchContents, notchLook } from "./notch";
import type { Cards, Page } from "./page";
import { startMenu } from "./start";
import { wallpaper } from "./wallpaper";
import { windows } from "./windows";

export const PAGES: Record<PartId, (page: Page) => Cards> = {
  dock: dockLook,
  behavior: dockBehavior,
  items: dockItems,
  start: startMenu,
  mascot,
  // `App` keeps it at hand whatever shows: it also refreshes the location.
  weather: () => [],
  notch: notchLook,
  contents: notchContents,
  music,
  clocks: clockStyle,
  numerals: clockNumerals,
  placement: clockPlacement,
  glass,
  wallpaper,
  windows,
  muelle,
};
