import { SLIDESHOW_MINUTES } from "../config";
import { Row, Segmented, SubRow, Toggle } from "../controls";
import { texts as t } from "../i18n";
import { WallpaperGallery } from "../WallpaperGallery";
import type { Cards, Page } from "./page";

export function wallpaper({ config, update, onWallpaper }: Page): Cards {
  const slideshow = config.wallpaperSlideshow ?? false;
  return [
    [
      <Row key="slideshow" label={t.wallpaperSlideshow} hint={t.wallpaperSlideshowHint}>
        <Toggle label={t.wallpaperSlideshow} checked={slideshow} onChange={(wallpaperSlideshow) => update({ wallpaperSlideshow })} />
      </Row>,
      <SubRow key="minutes" label={t.wallpaperSlideshowInterval} open={slideshow}>
        <Segmented<string>
          label={t.wallpaperSlideshowInterval}
          value={String(config.wallpaperSlideshowMinutes ?? 30)}
          options={SLIDESHOW_MINUTES.map((minutes) => ({
            value: String(minutes),
            label: t.wallpaperSlideshowMinutes.replace("{minutes}", String(minutes)),
          }))}
          onChange={(minutes) => update({ wallpaperSlideshowMinutes: Number(minutes) })}
        />
      </SubRow>,
    ],
    [<WallpaperGallery key="gallery" label={t.wallpaperGalleryTitle} texts={t} onApplied={onWallpaper} />],
  ];
}
