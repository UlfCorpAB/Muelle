import {
  type DockAutoHideSpeed, type DockDensity, type DockHidingMode, type DockPosition,
  DOCK_EDGE_GAP, ICON_SIZE, MAX_MAGNIFIED_SIZE,
} from "../config";
import { FeatureTile, FeatureTiles, Row, Segmented, Select, Slider, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { DockDensityPreview, DockItemPreview, DockPreview, HidingPreview } from "../visuals";
import type { Cards, Page } from "./page";

export function dockLook({ config, update, wallpaper, displays }: Page): Cards {
  const selected = displays.find((display) => display.id.toLowerCase() === config.dockMonitor?.toLowerCase());
  const monitors = [
    { value: "", label: t.dockMonitorAutomatic },
    ...displays.map((display, index) => ({
      value: display.id,
      label: `${index + 1} · ${display.name} · ${display.width} × ${display.height}${display.primary ? ` · ${t.dockMonitorPrimary}` : ""}`,
    })),
  ];
  if (config.dockMonitor && !selected) monitors.push({ value: config.dockMonitor, label: t.dockMonitorDisconnected });
  const at = (position: DockPosition) => <DockPreview position={position} iconSize={config.iconSize} wallpaper={wallpaper} />;
  return [
    [
      <VisualChoices<DockPosition>
        key="position"
        label={t.dockPosition}
        value={config.dockPosition}
        options={[
          { value: "left", label: t.dockPositionLeft, preview: at("left") },
          { value: "bottom", label: t.dockPositionBottom, preview: at("bottom") },
          { value: "right", label: t.dockPositionRight, preview: at("right") },
        ]}
        onChange={(dockPosition) => update({ dockPosition })}
      />,
      <VisualChoices<DockDensity>
        key="density"
        label={t.dockDensity}
        value={config.dockDensity ?? "normal"}
        options={[
          { value: "compact", label: t.dockDensityCompact, preview: <DockDensityPreview density="compact" /> },
          { value: "normal", label: t.dockDensityNormal, preview: <DockDensityPreview density="normal" /> },
          { value: "spacious", label: t.dockDensitySpacious, preview: <DockDensityPreview density="spacious" /> },
        ]}
        onChange={(dockDensity) => update({ dockDensity })}
      />,
    ],
    [
      <Row key="size" label={t.size}>
        <Slider label={t.size} value={config.iconSize} min={ICON_SIZE.min} max={ICON_SIZE.max}
          onChange={(iconSize) => update({ iconSize })} />
      </Row>,
      <Row key="magnification" label={t.magnification} hint={t.magnificationHint}>
        <Toggle label={t.magnification} checked={config.magnification} onChange={(magnification) => update({ magnification })} />
      </Row>,
      <SubRow key="magnifiedSize" label={t.magnifiedSize} open={config.magnification}>
        <Slider label={t.magnifiedSize} value={config.magnifiedSize} min={config.iconSize} max={MAX_MAGNIFIED_SIZE}
          onChange={(magnifiedSize) => update({ magnifiedSize })} />
      </SubRow>,
      <Row key="edgeGap" label={t.dockEdgeGap}>
        <Slider label={t.dockEdgeGap} value={config.dockEdgeGap ?? 8} min={DOCK_EDGE_GAP.min} max={DOCK_EDGE_GAP.max}
          onChange={(dockEdgeGap) => update({ dockEdgeGap })} />
      </Row>,
      <Row key="monitor" label={t.dockMonitor}>
        <Select label={t.dockMonitor} value={selected?.id ?? config.dockMonitor ?? ""} options={monitors}
          onChange={(dockMonitor) => update({ dockMonitor: dockMonitor || null })} />
      </Row>,
    ],
  ];
}

export function dockBehavior({ config, update, wallpaper }: Page): Cards {
  const hiding = (mode: DockHidingMode) => <HidingPreview mode={mode} target="dock" wallpaper={wallpaper} />;
  return [
    [
      <VisualChoices<DockHidingMode>
        key="hiding"
        label={t.dockHidingMode}
        value={config.autoHide ? "automatic" : config.smartHide ? "intelligent" : "visible"}
        options={[
          { value: "visible", label: t.dockHidingVisible, hint: t.dockHidingVisibleHint, preview: hiding("visible") },
          { value: "automatic", label: t.dockHidingAutomatic, hint: t.dockHidingAutomaticHint, preview: hiding("automatic") },
          { value: "intelligent", label: t.dockHidingIntelligent, hint: t.dockHidingIntelligentHint, preview: hiding("intelligent") },
        ]}
        onChange={(mode) => update({ autoHide: mode === "automatic", smartHide: mode === "intelligent" })}
      />,
      <SubRow key="hidingSpeed" label={t.dockAutoHideSpeed} open={config.autoHide || (config.smartHide ?? false)}>
        <Segmented<DockAutoHideSpeed>
          label={t.dockAutoHideSpeed}
          value={config.dockAutoHideSpeed ?? "normal"}
          options={[
            { value: "smooth", label: t.dockAutoHideSmooth },
            { value: "normal", label: t.dockDensityNormal },
            { value: "fast", label: t.genieSpeedFast },
          ]}
          onChange={(dockAutoHideSpeed) => update({ dockAutoHideSpeed })}
        />
      </SubRow>,
    ],
    [
      <Row key="bounce" label={t.bounceOnOpen}>
        <Toggle label={t.bounceOnOpen} checked={config.bounceOnOpen} onChange={(bounceOnOpen) => update({ bounceOnOpen })} />
      </Row>,
      <Row key="indicators" label={t.showIndicators}>
        <Toggle label={t.showIndicators} checked={config.showIndicators} onChange={(showIndicators) => update({ showIndicators })} />
      </Row>,
      <Row key="recents" label={t.showRecents} hint={t.showRecentsHint}>
        <Toggle label={t.showRecents} checked={config.showRecents} onChange={(showRecents) => update({ showRecents })} />
      </Row>,
      <Row key="jumpLists" label={t.jumpLists} hint={t.jumpListsHint}>
        <Toggle label={t.jumpLists} checked={config.jumpLists} onChange={(jumpLists) => update({ jumpLists })} />
      </Row>,
    ],
  ];
}

export function dockItems({ config, update, onChooseFolder }: Page): Cards {
  return [[
    <FeatureTiles key="items" label={t.dockItems} columns={4}>
      <FeatureTile label={t.showStart} preview={<DockItemPreview item="start" />}
        checked={config.showStart ?? true} onChange={(showStart) => update({ showStart })} />
      <FeatureTile label={t.pinExplorer} hint={t.pinExplorerHint} preview={<DockItemPreview item="explorer" />}
        checked={config.pinExplorer ?? true} onChange={(pinExplorer) => update({ pinExplorer })} />
      <FeatureTile label={t.showDownloads} preview={<DockItemPreview item="downloads" />}
        checked={config.showDownloads ?? true} onChange={(showDownloads) => update({ showDownloads })} />
      <FeatureTile label={t.showTrash} preview={<DockItemPreview item="trash" />}
        checked={config.showTrash ?? true} onChange={(showTrash) => update({ showTrash })} />
    </FeatureTiles>,
    <Row key="folder" label={t.shortcutsFolder} hint={config.shortcutsFolder ?? t.shortcutsFolderHint}>
      <div className="push-group">
        {config.shortcutsFolder ? (
          <button type="button" className="push" onClick={() => update({ shortcutsFolder: null })}>{t.shortcutsFolderRemove}</button>
        ) : null}
        <button type="button" className="push" onClick={onChooseFolder}>{t.shortcutsFolderChoose}</button>
      </div>
    </Row>,
  ]];
}
