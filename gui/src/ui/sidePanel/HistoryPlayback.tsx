// Display > Deformed, Animate on a history case: the playback's controls (play and pause, the step drawn with its
// time, the speed and the loop). The player itself is `historyPlayer`.

import { t } from "../../i18n";
import { PLAY_SPEEDS } from "../../model/historyPlayback";
import { useStore } from "../../state/store";
import { drawStep, pause, play, setPlayback, usePlayer } from "../historyPlayer";

export function HistoryPlayback() {
  const p = usePlayer();
  if (p.status === "none") return <p className="hint note">{t("side.playNone")}</p>;
  if (p.status !== "ready") return <p className="hint note">{t("side.playLoading")}</p>;
  const f = p.frames[p.index];
  return (
    <div className="history-playback">
      <div className="row">
        <button aria-label={p.playing ? t("side.pause") : t("side.play")} title={p.playing ? t("side.pause") : t("side.play")} onClick={() => (p.playing ? pause() : play())}>
          {p.playing ? "❚❚" : "▶"}
        </button>
        <input type="range" aria-label={t("side.playStep")} min={0} max={p.frames.length - 1} value={p.index} onChange={(e) => void drawStep(Number(e.target.value))} />
      </div>
      <p className="hint note play-at" aria-busy={p.waiting}>
        {t("side.playAt", { n: f.number, i: p.index + 1, count: p.frames.length, t: String(Number(f.time.toPrecision(6))) })}
        {p.waiting ? " …" : ""}
      </p>
      <label className="row">
        <span>{t("side.playSpeed")}</span>
        <select aria-label={t("side.playSpeed")} value={p.speed} onChange={(e) => setPlayback({ speed: Number(e.target.value) })}>
          {PLAY_SPEEDS.map((v) => (
            <option key={v} value={v}>
              {t("side.playSpeedValue", { v })}
            </option>
          ))}
        </select>
      </label>
      <label className="check">
        <input type="checkbox" checked={p.loop} onChange={(e) => setPlayback({ loop: e.target.checked })} /> {t("side.playLoop")}
      </label>
      <button onClick={() => useStore.getState().openDialog("exportAnimation")}>{t("cmd.exportAnimation")}</button>
      {p.keptOnly && <p className="hint note">{t("side.playKept")}</p>}
      <p className="hint">{t("side.playHint")}</p>
    </div>
  );
}
