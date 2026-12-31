import { type GenieSpeed, openAnimationSettings } from "../config";
import { Row, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { SpeedPreview } from "../visuals";
import type { Cards, Page } from "./page";

export function windows({ config, update, animations }: Page): Cards {
  return [
    [
      <Row key="genie" label={t.genie} hint={t.genieHint}>
        <Toggle label={t.genie} checked={config.genie} onChange={(genie) => update({ genie })} />
      </Row>,
      <SubRow key="genieSpeed" label={t.genieSpeed} open={config.genie} stacked>
        <VisualChoices<GenieSpeed>
          label={t.genieSpeed}
          hideLabel
          value={config.genieSpeed}
          options={[
            { value: "normal", label: t.genieSpeedNormal, preview: <SpeedPreview speed="normal" />, detail: "0.5 s" },
            { value: "fast", label: t.genieSpeedFast, preview: <SpeedPreview speed="fast" />, detail: "0.35 s" },
            { value: "faster", label: t.genieSpeedFaster, preview: <SpeedPreview speed="faster" />, detail: "0.25 s" },
          ]}
          onChange={(genieSpeed) => update({ genieSpeed })}
        />
      </SubRow>,
      ...(config.genie && !animations ? [
        <Row key="genieOff" label={t.genieOff} hint={t.genieOffHint}>
          <button type="button" className="push" onClick={() => void openAnimationSettings()}>{t.genieOffAction}</button>
        </Row>,
      ] : []),
    ],
    [
      <Row key="minimized" label={t.showMinimized} hint={t.showMinimizedHint}>
        <Toggle label={t.showMinimized} checked={config.showMinimized} onChange={(showMinimized) => update({ showMinimized })} />
      </Row>,
      <Row key="workspaces" label={t.showOtherWorkspaces} hint={t.showOtherWorkspacesHint}>
        <Toggle label={t.showOtherWorkspaces} checked={config.showOtherWorkspaces ?? false}
          onChange={(showOtherWorkspaces) => update({ showOtherWorkspaces })} />
      </Row>,
    ],
  ];
}
