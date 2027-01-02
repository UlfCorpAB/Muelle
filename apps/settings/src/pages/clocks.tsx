import { type ClockSize, type Config, isGlassClock, type LockClockFont, type LockClockPlacement, type LockClockStyle } from "../config";
import { Need, Row, Segmented, Slider, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { type GlassNumerals, LockClockPreview, LockClockStylePreview } from "../visuals";
import type { Cards, Page, Setting } from "./page";

/** As the dock draws the lock-screen clock, also with a file from before it. */
export const lockClockOf = (config: Config) => ({
  on: config.lockClock ?? true,
  style: config.lockClockStyle ?? "glass",
  placement: config.lockClockPlacement ?? "center",
  size: config.lockClockSize ?? "medium",
  glass: {
    font: config.lockClockFont ?? "stencil",
    weight: config.lockClockWeight ?? 75,
    translucency: config.lockClockTranslucency ?? 60,
  } satisfies GlassNumerals,
});

/** The day the pictures show, at 9:41. */
export const EXAMPLE_DATE = new Intl.DateTimeFormat("en", { weekday: "short", month: "short", day: "numeric" })
  .format(new Date(2026, 3, 23)).replaceAll(",", "");

const lockClockNeeded = ({ config, update }: Page): Setting[] => lockClockOf(config).on ? [] : [
  <Need key="need" what={t.lockClockOff} action={t.turnOn} onAction={() => update({ lockClock: true })} />,
];

export function clockStyle({ config, update, wallpaper }: Page): Cards {
  const { on, style, glass } = lockClockOf(config);
  return [
    [
      <Row key="lockClock" label={t.lockClock} hint={t.lockClockHint}>
        <Toggle label={t.lockClock} checked={on} onChange={(lockClock) => update({ lockClock })} />
      </Row>,
      <SubRow key="style" label={t.lockClockStyle} stacked open={on}>
        <VisualChoices<LockClockStyle>
          label={t.lockClockStyle}
          hideLabel
          columns={4}
          value={style}
          options={([
            ["glass", t.lockClockGlass, t.lockClockGlassHint],
            ["frosted", t.lockClockFrosted, t.lockClockFrostedHint],
            ["hour", t.lockClockHour, t.lockClockHourHint],
            ["stack", t.lockClockStack, t.lockClockStackHint],
            ["passing", t.lockClockPassing, t.lockClockPassingHint],
            ["ring", t.lockClockRing, t.lockClockRingHint],
            ["layers", t.lockClockLayers, t.lockClockLayersHint],
            ["tall", t.lockClockTall, t.lockClockTallHint],
            ["flip", t.lockClockFlip, t.lockClockFlipHint],
            ["horizon", t.lockClockHorizon, t.lockClockHorizonHint],
            ["bricks", t.lockClockBricks, t.lockClockBricksHint],
          ] as const).map(([value, label, hint]) => ({
            value, label, hint,
            preview: <LockClockStylePreview style={value} glass={glass} date={EXAMPLE_DATE} wallpaper={wallpaper} />,
          }))}
          onChange={(lockClockStyle) => update({ lockClockStyle })}
        />
      </SubRow>,
    ],
    [
      <Row key="desktopClock" label={t.desktopClock} hint={t.desktopClockHint}>
        <Toggle label={t.desktopClock} checked={config.desktopClock ?? true} onChange={(desktopClock) => update({ desktopClock })} />
      </Row>,
    ],
  ];
}

export function clockNumerals(page: Page): Cards {
  const { config, update, wallpaper } = page;
  const { on, style, glass } = lockClockOf(config);
  const open = on && isGlassClock(style);
  return [
    on && !open ? [
      <Need key="need" what={t.numeralsGlass} why={t.numeralsGlassHint} action={t.useGlass}
        onAction={() => update({ lockClockStyle: "glass" })} />,
    ] : lockClockNeeded(page),
    [
      <SubRow key="font" label={t.lockClockFont} stacked open={open}>
        <VisualChoices<LockClockFont>
          label={t.lockClockFont}
          hideLabel
          columns={3}
          value={glass.font}
          options={([
            ["standard", t.lockClockFontStandard],
            ["rounded", t.lockClockFontRounded],
            ["stencil", t.lockClockFontStencil],
            ["serif", t.lockClockFontSerif],
            ["slab", t.lockClockFontSlab],
            ["rails", t.lockClockFontRails],
          ] as const).map(([value, label]) => ({
            value, label,
            preview: <LockClockStylePreview style="glass" glass={{ ...glass, font: value, translucency: 0 }} wallpaper={wallpaper} />,
          }))}
          onChange={(lockClockFont) => update({ lockClockFont })}
        />
      </SubRow>,
      <SubRow key="weight" label={t.lockClockWeight} open={open}>
        <Slider label={t.lockClockWeight} unit="%" value={glass.weight} min={0} max={100}
          onChange={(lockClockWeight) => update({ lockClockWeight })} />
      </SubRow>,
      <SubRow key="translucency" label={t.lockClockTranslucency} hint={t.lockClockTranslucencyHint} open={open}>
        <Slider label={t.lockClockTranslucency} unit="%" value={glass.translucency} min={0} max={100}
          onChange={(lockClockTranslucency) => update({ lockClockTranslucency })} />
      </SubRow>,
    ],
  ];
}

export function clockPlacement(page: Page): Cards {
  const { config, update, wallpaper } = page;
  const { on, style, glass, placement, size } = lockClockOf(config);
  return [
    lockClockNeeded(page),
    [
      <SubRow key="placement" label={t.lockClockPlacement} stacked open={on}>
        <VisualChoices<LockClockPlacement>
          label={t.lockClockPlacement}
          hideLabel
          columns={2}
          value={placement}
          options={([
            ["top", t.lockClockTop, t.lockClockTopHint],
            ["center", t.lockClockCenter, undefined],
            ["bottomLeft", t.lockClockBottomLeft, undefined],
            ["bottomRight", t.lockClockBottomRight, undefined],
          ] as const).map(([value, label, hint]) => ({
            value, label, hint,
            preview: <LockClockPreview style={style} glass={glass} placement={value} size={size} date={EXAMPLE_DATE} wallpaper={wallpaper} />,
          }))}
          onChange={(lockClockPlacement) => update({ lockClockPlacement })}
        />
      </SubRow>,
      <SubRow key="size" label={t.lockClockSize} open={on}>
        <Segmented<ClockSize>
          label={t.lockClockSize}
          value={size}
          options={[
            { value: "small", label: t.small },
            { value: "medium", label: t.medium },
            { value: "large", label: t.large },
          ]}
          onChange={(lockClockSize) => update({ lockClockSize })}
        />
      </SubRow>,
    ],
  ];
}
