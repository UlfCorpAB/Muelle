import type { DockHidingMode, IslandMaterial, IslandStyle } from "../config";
import { FeatureTile, FeatureTiles, Need, Row, Segmented, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import {
  AccessoriesTilePreview, DisplaysTilePreview, HidingPreview, IslandPreview, MonitorTilePreview, MusicTilePreview,
  NotificationsTilePreview, UsageTilePreview,
} from "../visuals";
import type { Cards, Page, Setting } from "./page";

/** What the pages of the Notch show first while it is off. */
export const notchNeeded = ({ config, update }: Page): Setting[] => config.menuBar ? [] : [
  <Need key="need" what={t.notchOff} why={t.notchOffHint} action={t.menuBarShow} onAction={() => update({ menuBar: true })} />,
];

export function notchLook({ config, update, wallpaper }: Page): Cards {
  const island = config.menuBar && (config.menuBarMusic || config.aiUsage);
  const notch = island && config.menuBarIslandStyle === "notch";
  const oled = config.menuBarOledNotch ?? true;
  const hiding = (mode: DockHidingMode) => <HidingPreview mode={mode} target="bar" wallpaper={wallpaper} />;
  return [
    [
      <Row key="menuBar" label={t.menuBarShow} hint={t.menuBarHint}>
        <Toggle label={t.menuBarShow} checked={config.menuBar} onChange={(menuBar) => update({ menuBar })} />
      </Row>,
      <SubRow key="hiding" label={t.menuBarHidingMode} stacked open={config.menuBar}>
        <VisualChoices<DockHidingMode>
          label={t.menuBarHidingMode}
          hideLabel
          value={config.menuBarAutoHide ? "automatic" : config.menuBarSmartHide ? "intelligent" : "visible"}
          options={[
            { value: "visible", label: t.dockHidingVisible, hint: t.menuBarHidingVisibleHint, preview: hiding("visible") },
            { value: "automatic", label: t.dockHidingAutomatic, hint: t.menuBarAutoHideHint, preview: hiding("automatic") },
            { value: "intelligent", label: t.dockHidingIntelligent, hint: t.menuBarHidingIntelligentHint, preview: hiding("intelligent") },
          ]}
          onChange={(mode) => update({ menuBarAutoHide: mode === "automatic", menuBarSmartHide: mode === "intelligent" })}
        />
      </SubRow>,
      <SubRow key="style" label={t.islandStyle} stacked open={island}>
        <VisualChoices<IslandStyle>
          label={t.islandStyle}
          hideLabel
          value={config.menuBarIslandStyle}
          options={[
            { value: "notch", label: t.islandStyleNotch, preview: <IslandPreview style="notch" oled={oled} wallpaper={wallpaper} /> },
            { value: "bubble", label: t.islandStyleBubble, preview: <IslandPreview style="bubble" wallpaper={wallpaper} /> },
          ]}
          onChange={(menuBarIslandStyle) => update({ menuBarIslandStyle })}
        />
      </SubRow>,
      <SubRow key="oled" label={t.oledNotch} hint={t.oledNotchHint} open={notch}>
        <Toggle label={t.oledNotch} checked={oled} onChange={(menuBarOledNotch) => update({ menuBarOledNotch })} />
      </SubRow>,
      <SubRow key="material" label={t.islandMaterial} hint={t.islandMaterialHint} open={notch}>
        <Segmented<IslandMaterial>
          label={t.islandMaterial}
          value={config.menuBarIslandMaterial ?? "black"}
          options={[
            { value: "black", label: t.islandMaterialBlack },
            { value: "frosted", label: t.islandMaterialFrosted },
          ]}
          onChange={(menuBarIslandMaterial) => update({ menuBarIslandMaterial })}
        />
      </SubRow>,
    ],
  ];
}

export function notchContents(page: Page): Cards {
  const { config, update, onChooseClockTarget } = page;
  return [
    notchNeeded(page),
    [
      <SubRow key="contents" label={t.menuBarContent} stacked open={config.menuBar}>
        <FeatureTiles label={t.menuBarContent} hideLabel>
          <FeatureTile label={t.menuBarMusic} hint={t.menuBarMusicHint} preview={<MusicTilePreview />}
            checked={config.menuBarMusic} onChange={(menuBarMusic) => update({ menuBarMusic })} />
          <FeatureTile label={t.aiUsage} hint={t.aiUsageHint} preview={<UsageTilePreview />}
            checked={config.aiUsage} onChange={(aiUsage) => update({ aiUsage })} />
          <FeatureTile label={t.accessoryBattery} hint={t.accessoryBatteryHint} preview={<AccessoriesTilePreview />}
            checked={config.accessoryBattery} onChange={(accessoryBattery) => update({ accessoryBattery })} />
          <FeatureTile label={t.menuBarSystemMonitor} hint={t.menuBarSystemMonitorHint} preview={<MonitorTilePreview />}
            checked={config.menuBarSystemMonitor ?? false} onChange={(menuBarSystemMonitor) => update({ menuBarSystemMonitor })} />
          <FeatureTile label={t.menuBarNotifications} hint={t.menuBarNotificationsHint} preview={<NotificationsTilePreview />}
            checked={config.menuBarNotifications ?? false} onChange={(menuBarNotifications) => update({ menuBarNotifications })} />
          <FeatureTile label={t.menuBarAllDisplays} hint={t.menuBarAllDisplaysHint} preview={<DisplaysTilePreview />}
            checked={config.menuBarAllDisplays ?? true} onChange={(menuBarAllDisplays) => update({ menuBarAllDisplays })} />
        </FeatureTiles>
      </SubRow>,
      <SubRow key="timer" label={t.menuBarTimer} hint={t.menuBarTimerHint} open={config.menuBar}>
        <Toggle label={t.menuBarTimer} checked={config.menuBarTimer ?? false} onChange={(menuBarTimer) => update({ menuBarTimer })} />
      </SubRow>,
      <SubRow key="clockTarget" label={t.clockTarget} hint={config.menuBarClockTarget ?? t.clockTargetDefault} open={config.menuBar}>
        <div className="push-group">
          {config.menuBarClockTarget ? (
            <button type="button" className="push" onClick={() => update({ menuBarClockTarget: null })}>{t.clockTargetReset}</button>
          ) : null}
          <button type="button" className="push" onClick={onChooseClockTarget}>{t.clockTargetChoose}</button>
        </div>
      </SubRow>,
    ],
  ];
}
