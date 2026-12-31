import { type AppearanceMode, type Glass, CORNER_RADIUS, TRANSPARENCY, glassOf } from "../config";
import { Row, Slider, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { ThemePreview } from "../visuals";
import type { Cards, Page } from "./page";

export function glass({ config, update, wallpaper }: Page): Cards {
  const chosen = glassOf(config.appearance);
  const chosenMode = config.appearanceMode ?? "auto";
  const transparency = config.transparency ?? TRANSPARENCY.usual;
  const corner = config.dockCornerRadius ?? CORNER_RADIUS.usual;
  const ownNotch = config.menuBarAppearance != null;
  const picture = (glass: Glass, mode: AppearanceMode) =>
    <ThemePreview glass={glass} mode={mode} transparency={transparency} corner={corner} wallpaper={wallpaper} />;
  const glasses = ([["frosted", t.themeFrosted], ["liquidGlass", t.themeLiquidGlass]] as const)
    .map(([value, label]) => ({ value, label, preview: picture(value, chosenMode) }));
  const modes = ([["auto", t.themeAuto], ["light", t.themeLight], ["dark", t.themeDark]] as const)
    .map(([value, label]) => ({ value, label, preview: picture(chosen, value) }));
  return [
    [
      <VisualChoices<Glass> key="theme" label={ownNotch ? t.themeDock : t.theme} value={chosen} options={glasses}
        onChange={(appearance) => update({ appearance })} />,
      <VisualChoices<AppearanceMode> key="mode" label={t.themeMode} value={chosenMode} options={modes}
        onChange={(appearanceMode) => update({ appearanceMode })} />,
    ],
    [
      <Row key="transparency" label={t.transparency} hint={t.transparencyHint}>
        <Slider label={t.transparency} unit="%" value={transparency} min={TRANSPARENCY.min} max={TRANSPARENCY.max}
          onChange={(value) => update({ transparency: value })} />
      </Row>,
      <Row key="corner" label={t.cornerRadius} hint={t.cornerRadiusHint}>
        <Slider label={t.cornerRadius} unit="%" value={corner} min={CORNER_RADIUS.min} max={CORNER_RADIUS.max}
          onChange={(value) => update({ dockCornerRadius: value })} />
      </Row>,
      <Row key="same" label={t.menuBarThemeSame} hint={t.menuBarThemeSameHint}>
        {/* Turning it off starts from the dock's theme, so nothing changes on
            screen until another theme is chosen. */}
        <Toggle label={t.menuBarThemeSame} checked={!ownNotch}
          onChange={(same) => update({ menuBarAppearance: same ? null : chosen })} />
      </Row>,
      <SubRow key="notch" label={t.menuBarTheme} stacked open={ownNotch}>
        <VisualChoices<Glass> label={t.menuBarTheme} hideLabel value={glassOf(config.menuBarAppearance ?? config.appearance)}
          options={glasses} onChange={(menuBarAppearance) => update({ menuBarAppearance })} />
      </SubRow>,
    ],
  ];
}
