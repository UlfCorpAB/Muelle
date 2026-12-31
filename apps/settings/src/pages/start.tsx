import { Row, SubRow, Toggle } from "../controls";
import { texts as t } from "../i18n";
import type { Cards, Page } from "./page";

export function startMenu({ config, update }: Page): Cards {
  const on = config.startMenu ?? true;
  return [[
    <Row key="startMenu" label={t.startMenu} hint={t.startMenuHint}>
      <Toggle label={t.startMenu} checked={on} onChange={(startMenu) => update({ startMenu })} />
    </Row>,
    <SubRow key="startMenuKey" label={t.startMenuKey} hint={t.startMenuKeyHint} open={on}>
      <Toggle label={t.startMenuKey} checked={config.startMenuKey ?? true} onChange={(startMenuKey) => update({ startMenuKey })} />
    </SubRow>,
  ]];
}
