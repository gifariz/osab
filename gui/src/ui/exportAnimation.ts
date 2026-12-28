// Display > Export Animation: the animation the active view plays (a history case's steps, or the swing of a
// static deformed shape, a mode or a buckling shape), and its export: each planned frame drawn on demand in that
// view at the frame size (`Viewport.captureFrame`), the title and stamp written on it, then encoded
// (export/encoders.ts) and saved through the app's save window (the browser downloads the file).

import { t } from "../i18n";
import { backend } from "../ipc/backend";
import type { FramePlan, ExportSettings, PlannedFrame } from "../model/animationExport";
import { bitRate } from "../model/animationExport";
import { playable, type PlayFrame } from "../model/historyPlayback";
import { modalResultsFor } from "../model/caseSet";
import { bucklingOf, caseOf, swingable } from "../scene/buildResultsScene";
import { fmt } from "../scene/format";
import { COLORS } from "../scene/palette";
import { useStore } from "../state/store";
import { gifWriter, videoConfig, videoWriter, type FrameWriter } from "../export/encoders";
import { drawStep, pause, usePlayer } from "./historyPlayer";
import type { Viewport } from "../viewport/Viewport";
import { CONTOUR_BANDS, CONTOUR_COLORS } from "../scene/areas";
import { activeLegend, type ShownLegend } from "./ViewportPanel";

/** What the active view animates now: a history case's steps, a swing, or nothing. */
export type AnimationSource =
  | { kind: "history"; caseId: string; frames: PlayFrame[]; index: number }
  | { kind: "swing"; mode: "deformed" | "modes" | "buckling"; caseId: string | null }
  | null;

/** The animation shown (read from the window's state and the playback). */
export function animationSource(s = useStore.getState(), p = usePlayer.getState()): AnimationSource {
  const d = s.display;
  const r = s.results;
  if (!r) return null;
  if (d.mode === "modes" || d.mode === "buckling") return d.animate ? { kind: "swing", mode: d.mode, caseId: null } : null;
  if (d.mode !== "deformed" || !d.animateDeformed) return null;
  const c = caseOf(r, d.caseId);
  if (playable(c)) return p.status === "ready" && p.key === `${s.resultsRun}|${c!.id}` ? { kind: "history", caseId: c!.id, frames: p.frames, index: p.index } : null;
  return swingable(c) ? { kind: "swing", mode: "deformed", caseId: c!.id } : null;
}

/** The text stamped at the bottom of a frame: the case and the step and time, or the mode. */
export function stampOf(src: NonNullable<AnimationSource>, f: PlannedFrame): string {
  const s = useStore.getState();
  if (src.kind === "history") {
    const step = src.frames[f.step ?? 0];
    return t("anim.stampStep", { case: src.caseId, n: step?.number ?? 0, t: fmt(f.time ?? step?.time ?? 0, 0, 4) });
  }
  if (src.mode === "modes") {
    const modal = s.results ? modalResultsFor(s.results, s.display.modeCase ?? null) : null;
    const m = modal?.modes.find((x) => x.mode === (s.display.modeNumber ?? 1)) ?? modal?.modes[0];
    return m ? t("anim.stampMode", { case: modal!.id, n: m.mode, p: fmt(m.period, 0, 4) }) : "";
  }
  if (src.mode === "buckling") {
    const b = s.results ? bucklingOf(s.results, s.display.bucklingCase, s.display.bucklingMode) : undefined;
    const id = s.results?.buckling?.find((x) => x.modes.includes(b!))?.id ?? "";
    return b ? t("anim.stampBuckling", { case: id, n: b.mode, f: fmt(b.factor, 0, 4) }) : "";
  }
  return src.caseId ?? "";
}

/** The frame's background colour: the theme's, white or black. */
export const backgroundOf = (s: ExportSettings) => (s.background === "white" ? "#ffffff" : s.background === "black" ? "#000000" : COLORS.background);

/** The title at the top and the stamp at the bottom, in a colour that reads on the background. */
function writeTexts(canvas: HTMLCanvasElement, background: string, title: string, stamp: string) {
  if (!title && !stamp) return;
  const ctx = canvas.getContext("2d")!;
  const px = Math.max(12, Math.round(canvas.height / 30));
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(background.slice(i, i + 2), 16) || 0);
  ctx.fillStyle = 0.3 * r + 0.59 * g + 0.11 * b < 128 ? "#f0f0f0" : "#202020";
  ctx.font = `${px}px "IBM Plex Sans", "Segoe UI", sans-serif`;
  ctx.textAlign = "left";
  if (title) {
    ctx.textBaseline = "top";
    ctx.fillText(title, px, px * 0.8);
  }
  if (stamp) {
    ctx.textBaseline = "bottom";
    ctx.fillText(stamp, px, canvas.height - px * 0.8);
  }
}

/** The view's contour legend on the frame's right: the colours from the top of the range down, values at their edges. */
export function drawLegend(canvas: HTMLCanvasElement, legend: ShownLegend, background: string) {
  const ctx = canvas.getContext("2d")!;
  const px = Math.max(10, Math.round(canvas.height / 45));
  const colours = [...CONTOUR_COLORS].reverse();
  const h = Math.min(canvas.height * 0.6, colours.length * px * 1.6);
  const [w, x, y] = [px, canvas.width - px * 8, (canvas.height - h) / 2];
  const band = h / colours.length;
  colours.forEach((c, i) => {
    ctx.fillStyle = c;
    ctx.fillRect(x, y + i * band, w, band + 0.5);
  });
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(background.slice(i, i + 2), 16) || 0);
  ctx.fillStyle = 0.3 * r + 0.59 * g + 0.11 * b < 128 ? "#f0f0f0" : "#202020";
  ctx.font = `${px}px "IBM Plex Sans", "Segoe UI", sans-serif`;
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(legend.unit, x, y - px);
  for (let i = 0; i <= CONTOUR_BANDS; i++) {
    const v = legend.max - ((legend.max - legend.min) * i) / CONTOUR_BANDS;
    ctx.fillText(legend.label(v), x + w + px * 0.4, y + (i + 1) * band);
  }
}

/** Why an export stopped: cancelled, or no encoder for the format. */
export class ExportStopped extends Error {}

/**
 * Draws and encodes the plan's frames in view `vp` (progress after each), then gives the file's bytes. A history
 * case's playback is paused and left at the step it showed.
 */
export async function encodeAnimation(
  vp: Viewport,
  src: NonNullable<AnimationSource>,
  s: ExportSettings,
  plan: FramePlan,
  progress: (done: number) => void,
  cancelled: () => boolean,
): Promise<Uint8Array> {
  const { width, height, fps } = plan;
  let writer: FrameWriter;
  if (s.format === "gif") writer = gifWriter(width, height, fps, s.colors, s.dither, s.repeat);
  else {
    const config = await videoConfig(s.format, width, height, fps, bitRate(s, width, height, fps));
    if (!config) throw new ExportStopped(s.format === "mp4" ? t("anim.noMp4") : t("anim.noWebm"));
    writer = videoWriter(s.format, config, fps);
  }
  const background = backgroundOf(s);
  const legend = activeLegend();
  const back = src.kind === "history" ? usePlayer.getState().index : null;
  if (back !== null) pause();
  try {
    for (let i = 0; i < plan.frames.length; i++) {
      if (cancelled()) throw new ExportStopped(t("anim.cancelled"));
      const f = plan.frames[i];
      if (f.step !== undefined && !(await drawStep(f.step))) throw new ExportStopped(t("anim.noStep"));
      const canvas = vp.captureFrame({ width, height, background, ...(f.swing !== undefined ? { swing: f.swing } : {}) });
      writeTexts(canvas, background, s.title, s.stamp ? stampOf(src, f) : "");
      // Area contours: their legend with the colours (one range for the whole animation).
      if (legend) drawLegend(canvas, legend, background);
      await writer.add(canvas);
      progress(i + 1);
    }
    return await writer.finish();
  } catch (e) {
    writer.close();
    throw e;
  } finally {
    if (back !== null) await drawStep(back);
  }
}

/** Saves the file through the save window (the browser: downloads it); where it went, or null when cancelled. */
export function saveAnimation(bytes: Uint8Array, s: ExportSettings, name: string): Promise<string | null> {
  const ext = s.format;
  return backend.saveFile(`${name}.${ext}`, bytes, { name: t(`anim.file.${ext}`), extensions: [ext] });
}
