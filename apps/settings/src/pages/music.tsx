import { SubRow, Toggle } from "../controls";
import { texts as t } from "../i18n";
import { notchNeeded } from "./notch";
import type { Cards, Page } from "./page";

export function music(page: Page): Cards {
  const { config, update, outputs, spotify, onConnectSpotify, onDisconnectSpotify } = page;
  const on = config.menuBar && config.menuBarMusic;
  const hidden = config.menuBarHiddenOutputs ?? [];
  return [
    notchNeeded(page),
    [
      <SubRow key="music" label={t.menuBarMusic} hint={t.menuBarMusicHint} open={config.menuBar}>
        <Toggle label={t.menuBarMusic} checked={config.menuBarMusic} onChange={(menuBarMusic) => update({ menuBarMusic })} />
      </SubRow>,
      <SubRow key="playerLyrics" label={t.playerLyrics} hint={t.playerLyricsHint} open={on}>
        <Toggle label={t.playerLyrics} checked={config.playerLyrics ?? true} onChange={(playerLyrics) => update({ playerLyrics })} />
      </SubRow>,
      <SubRow key="menuBarLyrics" label={t.menuBarLyrics} hint={t.menuBarLyricsHint} open={on}>
        <Toggle label={t.menuBarLyrics} checked={config.menuBarLyrics ?? true} onChange={(menuBarLyrics) => update({ menuBarLyrics })} />
      </SubRow>,
      <SubRow
        key="spotify"
        label={t.spotify}
        hint={spotify === "connected" ? t.spotifyConnectedHint
          : spotify === "expired" ? t.spotifyExpiredHint
          : spotify === "waiting" ? t.spotifyWaitingHint
          : spotify === "failed" ? t.spotifyFailedHint
          : t.spotifyHint}
        open={on}
      >
        {spotify === "connected" ? (
          <button type="button" className="push" onClick={onDisconnectSpotify}>{t.spotifyDisconnect}</button>
        ) : (
          <button type="button" className="push" disabled={spotify === null || spotify === "waiting"} onClick={onConnectSpotify}>
            {spotify === "waiting" ? t.spotifyWaiting : spotify === "expired" ? t.spotifyReconnect : t.spotifyConnect}
          </button>
        )}
      </SubRow>,
      <SubRow key="outputs" label={t.audioOutputs} hint={t.audioOutputsHint} stacked open={on}>
        <div className="output-list">
          {outputs?.length === 0 ? <span className="row-hint">{t.audioOutputsNone}</span> : null}
          {outputs?.map((output) => (
            <div className="output-choice" key={output.id}>
              <span className="output-name">
                {output.name}
                {output.default ? <span className="output-current"> · {t.audioOutputsCurrent}</span> : null}
              </span>
              <Toggle
                label={output.name}
                checked={!hidden.includes(output.id)}
                onChange={(shown) => update({
                  menuBarHiddenOutputs: shown ? hidden.filter((id) => id !== output.id) : [...hidden, output.id],
                })}
              />
            </div>
          ))}
        </div>
      </SubRow>,
    ],
  ];
}
