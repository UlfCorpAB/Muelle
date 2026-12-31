import { Row, SubRow, Toggle } from "../controls";
import { texts as t } from "../i18n";
import type { Cards, Page } from "./page";

export function muelle(page: Page): Cards {
  const { config, update, confirmingReset } = page;
  return [
    [
      <Row key="autostart" label={t.autostart}>
        <Toggle label={t.autostart} checked={page.autostart} onChange={page.onAutostart} />
      </Row>,
    ],
    [
      <Row key="version" label={t.updatesNow} hint={page.version.hint}>{page.version.action}</Row>,
      <Row key="check" label={t.checkUpdates} hint={t.checkUpdatesHint}>
        <Toggle label={t.checkUpdates} checked={config.checkUpdates} onChange={(checkUpdates) => update({ checkUpdates })} />
      </Row>,
      <SubRow key="install" label={t.autoUpdate} hint={t.autoUpdateHint} open={config.checkUpdates}>
        <Toggle label={t.autoUpdate} checked={config.autoUpdate} onChange={(autoUpdate) => update({ autoUpdate })} />
      </SubRow>,
    ],
    [
      <Row key="project" label={t.githubTitle} hint={page.projectError ? t.githubError : t.githubStar}>
        <button type="button" className="push" onClick={page.onProject}>{t.githubOpen}</button>
      </Row>,
      <Row key="reset" label={t.reset} hint={confirmingReset ? t.resetConfirmHint : t.resetHint}>
        <button type="button" className={confirmingReset ? "push push-danger" : "push"} onClick={page.onReset}>
          {confirmingReset ? t.resetConfirm : t.resetButton}
        </button>
      </Row>,
    ],
  ];
}
