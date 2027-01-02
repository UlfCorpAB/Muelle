import type { StartMenuPlace } from "../config";
import { Row, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { StartMenuPreview } from "../visuals";
import type { Cards, Page } from "./page";

export function startMenu({ config, update, wallpaper }: Page): Cards {
  const on = config.startMenu ?? true;
  const position = config.dockPosition;
  const at = (place: StartMenuPlace) => <StartMenuPreview place={place} position={position} wallpaper={wallpaper} />;
  return [[
    <Row key="startMenu" label={t.startMenu} hint={t.startMenuHint}>
      <Toggle label={t.startMenu} checked={on} onChange={(startMenu) => update({ startMenu })} />
    </Row>,
    <SubRow key="startMenuKey" label={t.startMenuKey} hint={t.startMenuKeyHint} open={on}>
      <Toggle label={t.startMenuKey} checked={config.startMenuKey ?? true} onChange={(startMenuKey) => update({ startMenuKey })} />
    </SubRow>,
    <SubRow key="startMenuPlace" label={t.startMenuPlace} stacked open={on}>
      <VisualChoices<StartMenuPlace>
        label={t.startMenuPlace}
        hideLabel
        value={config.startMenuPlace ?? "dock"}
        options={[
          { value: "dock", label: position === "bottom" ? t.startMenuAbove : t.startMenuBeside, preview: at("dock") },
          { value: "center", label: t.startMenuCenter, preview: at("center") },
        ]}
        onChange={(startMenuPlace) => update({ startMenuPlace })}
      />
    </SubRow>,
  ]];
}
