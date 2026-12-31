import type { MascotCharacter } from "../config";
import { Row, SubRow, Toggle, VisualChoices } from "../controls";
import { texts as t } from "../i18n";
import { MascotPreview } from "../visuals";
import type { Cards, Page } from "./page";

export function mascot({ config, update }: Page): Cards {
  // Choosing one, even the same again, has it say hello on the dock.
  const choose = (mascotCharacter: MascotCharacter) => update({ mascotCharacter }, true);
  return [[
    <Row key="mascot" label={t.mascotShow} hint={t.mascotHint}>
      <Toggle label={t.mascotShow} checked={config.mascot} onChange={(mascot) => update({ mascot })} />
    </Row>,
    <SubRow key="character" label={t.mascotCharacter} stacked open={config.mascot}>
      <VisualChoices<MascotCharacter>
        label={t.mascotCharacter}
        hideLabel
        value={config.mascotCharacter ?? "crab"}
        options={[
          { value: "crab", label: t.mascotCrab, preview: <MascotPreview character="crab" /> },
          { value: "capybara", label: t.mascotCapybara, preview: <MascotPreview character="capybara" /> },
          { value: "olga", label: t.mascotOlga, preview: <MascotPreview character="olga" /> },
        ]}
        onChange={choose}
        onReselect={choose}
      />
    </SubRow>,
    <SubRow key="always" label={t.mascotAlwaysVisible} hint={t.mascotAlwaysVisibleHint} open={config.mascot}>
      <Toggle label={t.mascotAlwaysVisible} checked={config.mascotAlwaysVisible ?? true}
        onChange={(mascotAlwaysVisible) => update({ mascotAlwaysVisible })} />
    </SubRow>,
    <SubRow key="break" label={t.mascotBreak} hint={t.mascotBreakHint} open={config.mascot}>
      <Toggle label={t.mascotBreak} checked={config.mascotBreakReminder ?? false}
        onChange={(mascotBreakReminder) => update({ mascotBreakReminder })} />
    </SubRow>,
  ]];
}
