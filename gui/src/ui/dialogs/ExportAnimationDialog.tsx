// Display > Export Animation: the settings of the file (format, size, frame rate, quality, timing, loop, background,
// title and stamp; kept with the preferences, with Reset to defaults), the frames, length and size it will have,
// then the export with its progress and Cancel. The frames are drawn one by one in the active view.

import { useEffect, useRef, useState } from "react";

import { t, type Key } from "../../i18n";
import { DEFAULT_EXPORT, EXPORT_SIZES, bitRate, framePlan, frameRate, readExportSettings, type Animation, type ExportSettings } from "../../model/animationExport";
import { usePrefs } from "../../state/prefs";
import { useStore } from "../../state/store";
import { videoConfig } from "../../export/encoders";
import { Dialog } from "../Dialog";
import { activeViewport } from "../ViewportPanel";
import { usePlayer } from "../historyPlayer";
import { ExportStopped, animationSource, encodeAnimation, saveAnimation } from "../exportAnimation";

const MB = 1024 * 1024;
const sizeText = (bytes: number) => (bytes >= MB ? t("anim.mb", { v: (bytes / MB).toFixed(bytes >= 100 * MB ? 0 : 1) }) : t("anim.kb", { v: Math.max(1, Math.round(bytes / 1024)) }));

export function ExportAnimationDialog() {
  const saved = usePrefs((p) => p.animationExport);
  const s = readExportSettings(saved);
  const set = (patch: Partial<ExportSettings>) => usePrefs.getState().set({ animationExport: { ...s, ...patch } });
  // What the view animates (read again when the window's state or the playback changes).
  useStore((x) => x.display);
  useStore((x) => x.results);
  usePlayer((p) => p.status);
  const src = animationSource();
  const history = src?.kind === "history" ? src : null;
  const [range, setRange] = useState<[number, number] | null>(null);
  const last = history ? history.frames.length - 1 : 0;
  const [from, to] = range ?? [0, last];
  const view = activeViewport()?.viewSize() ?? { width: 1280, height: 720 };
  const anim: Animation = history ? { kind: "history", frames: history.frames, from, to } : { kind: "swing" };
  const plan = src ? framePlan(s, anim, view) : null;
  // Whether the computer can encode the video format at this size (MP4 needs an H.264 encoder).
  const [support, setSupport] = useState<"checking" | "ok" | "none">("checking");
  const fps = plan?.fps ?? frameRate(s);
  const key = plan ? `${s.format}|${plan.width}|${plan.height}|${fps}|${bitRate(s, plan.width, plan.height, fps)}` : "";
  useEffect(() => {
    if (s.format === "gif" || !plan) return setSupport("ok");
    let live = true;
    setSupport("checking");
    void videoConfig(s.format, plan.width, plan.height, fps, bitRate(s, plan.width, plan.height, fps)).then((c) => live && setSupport(c ? "ok" : "none"));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const [run, setRun] = useState<{ done: number; total: number } | null>(null);
  const [note, setNote] = useState<{ text: string; error: boolean } | null>(null);
  const stop = useRef(false);
  const start = async () => {
    const vp = activeViewport();
    if (!vp || !src || !plan) return;
    stop.current = false;
    setNote(null);
    setRun({ done: 0, total: plan.frames.length });
    try {
      const bytes = await encodeAnimation(vp, src, s, plan, (done) => setRun({ done, total: plan.frames.length }), () => stop.current);
      setRun(null);
      const name = (history?.caseId ?? src.caseId ?? useStore.getState().fileName.replace(/\.[^.]*$/, "")) || "animation";
      const where = await saveAnimation(bytes, s, name);
      if (where) setNote({ text: t("anim.saved", { where, size: sizeText(bytes.length) }), error: false });
    } catch (e) {
      setRun(null);
      setNote({ text: e instanceof ExportStopped ? e.message : t("anim.failed", { why: e instanceof Error ? e.message : String(e) }), error: !(e instanceof ExportStopped && stop.current) });
    }
  };

  const close = () => {
    stop.current = true;
    useStore.getState().openDialog(null);
  };
  const num = (label: Key, value: number, onChange: (v: number) => void, attrs: { min?: number; max?: number; step?: number } = {}) => (
    <label className="row">
      <span>{t(label)}</span>
      <input type="number" aria-label={t(label)} value={value} {...attrs} onChange={(e) => e.target.value !== "" && Number.isFinite(Number(e.target.value)) && onChange(Number(e.target.value))} style={{ width: 90 }} />
    </label>
  );
  const busy = run !== null;
  const stepText = (i: number) => (history ? t("anim.stepAt", { n: history.frames[i]?.number ?? 0, t: String(Number((history.frames[i]?.time ?? 0).toPrecision(6))) }) : "");
  return (
    <Dialog
      title={t("anim.title")}
      buttons={
        <>
          {busy ? (
            <button onClick={() => (stop.current = true)}>{t("dlg.cancel")}</button>
          ) : (
            <button className="primary" disabled={!plan || support !== "ok"} onClick={() => void start()}>
              {t("anim.export")}
            </button>
          )}
          <button disabled={busy} onClick={() => usePrefs.getState().set({ animationExport: { ...DEFAULT_EXPORT } })}>
            {t("anim.reset")}
          </button>
          <button disabled={busy} onClick={close}>
            {t("dlg.close")}
          </button>
        </>
      }
    >
      {!src && <p className="hint note">{t("anim.nothing")}</p>}
      <fieldset disabled={busy || !src}>
        <label className="row">
          <span>{t("anim.format")}</span>
          <select aria-label={t("anim.format")} value={s.format} onChange={(e) => set({ format: e.target.value as ExportSettings["format"] })}>
            <option value="webm">{t("anim.file.webm")}</option>
            <option value="mp4">{t("anim.file.mp4")}</option>
            <option value="gif">{t("anim.file.gif")}</option>
          </select>
        </label>
        <label className="row">
          <span>{t("anim.size")}</span>
          <select aria-label={t("anim.size")} value={s.size} onChange={(e) => set({ size: e.target.value as ExportSettings["size"] })}>
            <option value="view">{t("anim.sizeView", { w: Math.round(view.width), h: Math.round(view.height) })}</option>
            {Object.entries(EXPORT_SIZES).map(([k, [w, h]]) => (
              <option key={k} value={k}>
                {t("anim.sizePreset", { name: k === "4k" ? "4K" : k, w, h })}
              </option>
            ))}
            <option value="custom">{t("anim.sizeCustom")}</option>
          </select>
        </label>
        {s.size === "custom" && (
          <div className="row">
            {num("anim.width", s.width, (width) => set({ width }), { min: 16, max: 7680 })}
            {num("anim.height", s.height, (height) => set({ height }), { min: 16, max: 7680 })}
          </div>
        )}
        {num("anim.fps", frameRate(s), (v) => set({ fps: v }), { min: 1, max: s.format === "gif" ? 50 : 120 })}
        {s.format !== "gif" ? (
          <>
            <label className="row">
              <span>{t("anim.quality")}</span>
              <select aria-label={t("anim.quality")} value={s.quality} onChange={(e) => set({ quality: e.target.value as ExportSettings["quality"] })}>
                <option value="low">{t("anim.qLow")}</option>
                <option value="medium">{t("anim.qMedium")}</option>
                <option value="high">{t("anim.qHigh")}</option>
                <option value="custom">{t("anim.qCustom")}</option>
              </select>
            </label>
            {s.quality === "custom" ? num("anim.bitrate", s.bitrate, (bitrate) => set({ bitrate }), { min: 0.1, max: 200, step: 0.5 }) : plan && <p className="hint note">{t("anim.bitrateIs", { v: (bitRate(s, plan.width, plan.height, plan.fps) / 1e6).toFixed(1) })}</p>}
          </>
        ) : (
          <>
            {num("anim.colors", s.colors, (colors) => set({ colors }), { min: 2, max: 256 })}
            <label className="check">
              <input type="checkbox" checked={s.dither} onChange={(e) => set({ dither: e.target.checked })} /> {t("anim.dither")}
            </label>
            {num("anim.skip", s.skip, (skip) => set({ skip }), { min: 0, max: 30 })}
            {num("anim.repeat", s.repeat, (repeat) => set({ repeat }), { min: 0, max: 1000 })}
            <p className="hint">{t("anim.repeatHint")}</p>
          </>
        )}
        {history ? (
          <>
            {num("anim.from", from + 1, (v) => setRange([Math.max(0, Math.min(to, v - 1)), to]), { min: 1, max: to + 1 })}
            <p className="hint note">{stepText(from)}</p>
            {num("anim.to", to + 1, (v) => setRange([from, Math.max(from, Math.min(last, v - 1))]), { min: from + 1, max: last + 1 })}
            <p className="hint note">{stepText(to)}</p>
            <label className="row">
              <span>{t("anim.timing")}</span>
              <select aria-label={t("anim.timing")} value={s.timing} onChange={(e) => set({ timing: e.target.value as ExportSettings["timing"] })}>
                <option value="speed">{t("anim.bySpeed")}</option>
                <option value="length">{t("anim.byLength")}</option>
              </select>
            </label>
            {s.timing === "speed" ? num("anim.speed", s.speed, (speed) => set({ speed }), { min: 0.01, max: 100, step: 0.25 }) : num("anim.length", s.length, (length) => set({ length }), { min: 0.1, max: 3600, step: 1 })}
          </>
        ) : (
          num("anim.cycles", s.cycles, (cycles) => set({ cycles }), { min: 1, max: 100 })
        )}
        <label className="row">
          <span>{t("anim.background")}</span>
          <select aria-label={t("anim.background")} value={s.background} onChange={(e) => set({ background: e.target.value as ExportSettings["background"] })}>
            <option value="theme">{t("anim.bgTheme")}</option>
            <option value="white">{t("anim.bgWhite")}</option>
            <option value="black">{t("anim.bgBlack")}</option>
          </select>
        </label>
        <label className="row">
          <span>{t("anim.titleText")}</span>
          <input type="text" aria-label={t("anim.titleText")} value={s.title} onChange={(e) => set({ title: e.target.value })} />
        </label>
        <label className="check">
          <input type="checkbox" checked={s.stamp} onChange={(e) => set({ stamp: e.target.checked })} /> {t("anim.stamp")}
        </label>
      </fieldset>
      {plan && (
        <p className="hint note anim-estimate">
          {t("anim.estimate", { n: plan.frames.length, w: plan.width, h: plan.height, s: plan.duration.toFixed(1), size: sizeText(plan.bytes) })}
        </p>
      )}
      {plan?.large && <p className="hint note warning">{t("anim.large")}</p>}
      {support === "none" && <p className="hint note warning">{s.format === "mp4" ? t("anim.noMp4") : t("anim.noWebm")}</p>}
      {run && (
        <div className="anim-progress">
          <progress max={run.total} value={run.done} aria-label={t("anim.progressLabel")} />
          <p className="hint note">{t("anim.progress", { i: run.done, n: run.total })}</p>
        </div>
      )}
      {note && <p className={`hint note${note.error ? " warning" : ""} anim-result`}>{note.text}</p>}
      <p className="hint">{t("anim.hint")}</p>
    </Dialog>
  );
}
