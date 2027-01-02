import { useEffect, useState } from "react";

/** A part of the display, in shares of it. */
export interface Area { left: number; top: number; right: number; bottom: number }

/** The wallpaper in cells, row by row, from 0 (black) to 1 (white). */
export type Light = readonly number[];
const ACROSS = 64;
const DOWN = 36;
/** As in the dock: see `wallpaper_light.rs`. */
const BRIGHT = .62;

/** Whether it is bright in an area, whole cells of it. */
export function isBright(light: Light, { left, top, right, bottom }: Area): boolean {
  const cells = (from: number, to: number, of: number) => {
    const first = Math.min(Math.max(Math.floor(from * of), 0), of - 1);
    return [first, Math.max(Math.min(Math.ceil(to * of), of), first + 1)] as const;
  };
  const [firstColumn, lastColumn] = cells(left, right, ACROSS);
  const [firstRow, lastRow] = cells(top, bottom, DOWN);
  let sum = 0;
  for (let row = firstRow; row < lastRow; row++) {
    for (let column = firstColumn; column < lastColumn; column++) sum += light[row * ACROSS + column];
  }
  return sum / ((lastRow - firstRow) * (lastColumn - firstColumn)) >= BRIGHT;
}

/** The one read last: every picture on a page asks for the same. */
let last: { of: string; light: Light | null; coming?: Promise<Light | null> } | null = null;

async function read(wallpaper: string): Promise<Light | null> {
  const image = new Image();
  image.src = wallpaper;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = ACROSS;
  canvas.height = DOWN;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return null;
  // Filling the display, as the pictures show it.
  const scale = Math.max(ACROSS / image.naturalWidth, DOWN / image.naturalHeight);
  const [wide, tall] = [image.naturalWidth * scale, image.naturalHeight * scale];
  context.imageSmoothingQuality = "high";
  context.drawImage(image, (ACROSS - wide) / 2, (DOWN - tall) / 2, wide, tall);
  const { data } = context.getImageData(0, 0, ACROSS, DOWN);
  return Array.from({ length: ACROSS * DOWN }, (_, cell) =>
    (data[cell * 4] * .2126 + data[cell * 4 + 1] * .7152 + data[cell * 4 + 2] * .0722) / 255);
}

/** The light of the wallpaper; nothing until it has been read. */
export function useLight(wallpaper: string | null): Light | null {
  const known = wallpaper !== null && last?.of === wallpaper ? last.light : null;
  const [light, setLight] = useState(known);
  useEffect(() => {
    if (wallpaper === null) return setLight(null);
    if (last?.of !== wallpaper) last = { of: wallpaper, light: null, coming: read(wallpaper).catch(() => null) };
    const asked = last!;
    let wanted = true;
    void asked.coming?.then((found) => {
      asked.light = found;
      if (wanted) setLight(found);
    });
    return () => { wanted = false; };
  }, [wallpaper]);
  return light;
}
