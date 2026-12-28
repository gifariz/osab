// Exporting an animation the view plays (Display > Export Animation): the settings (kept in the preferences) and the
// frame plan they give: the frame size, the frame rate, every frame's time and what it draws (a history case's step
// or a swing's phase), the length and an estimate of the file's size. Pure: the export (ui/exportAnimation.ts) draws
// the planned frames one by one, so a slow computer never drops one.

import { frameAt, type PlayFrame } from "./historyPlayback";

export type ExportFormat = "webm" | "mp4" | "gif";
export type ExportSize = "view" | "720p" | "1080p" | "1440p" | "4k" | "custom";
export type ExportQuality = "low" | "medium" | "high" | "custom";

export interface ExportSettings {
  format: ExportFormat;
  size: ExportSize;
  /** The custom size, pixels. */
  width: number;
  height: number;
  /** Frames a second; null: the format's own default (30, GIF 15). */
  fps: number | null;
  /** Video: a quality level, or a bit rate of its own (`bitrate`, Mbit/s). */
  quality: ExportQuality;
  bitrate: number;
  /** GIF: colours per frame (2 to 256), dithering, frames skipped between two kept, times played (0: forever). */
  colors: number;
  dither: boolean;
  skip: number;
  repeat: number;
  /** A history case: at a speed (times real time) or in a total length (seconds). */
  timing: "speed" | "length";
  speed: number;
  length: number;
  /** A swing (a mode, a buckling or a static deformed shape): how many full cycles. */
  cycles: number;
  background: "theme" | "white" | "black";
  /** Burned into each frame: a title at the top, the case and its step or time at the bottom. */
  title: string;
  stamp: boolean;
}

export const DEFAULT_EXPORT: ExportSettings = {
  format: "webm",
  size: "view",
  width: 1920,
  height: 1080,
  fps: null,
  quality: "medium",
  bitrate: 8,
  colors: 256,
  dither: false,
  skip: 0,
  repeat: 0,
  timing: "speed",
  speed: 1,
  length: 10,
  cycles: 2,
  background: "theme",
  title: "",
  stamp: false,
};

export const EXPORT_SIZES: Record<Exclude<ExportSize, "view" | "custom">, [number, number]> = {
  "720p": [1280, 720],
  "1080p": [1920, 1080],
  "1440p": [2560, 1440],
  "4k": [3840, 2160],
};

/** One swing of a mode or deformed shape, seconds (as the view plays it). */
export const SWING_PERIOD = 1.6;
/** The largest frame side, pixels. */
export const MAX_SIDE = 7680;
/** Above these the dialog warns before it starts. */
export const LARGE_BYTES = 200 * 1024 * 1024;
export const LARGE_FRAMES = 3000;

/** Video bits per pixel per frame of each quality level. */
const BITS_PER_PIXEL = { low: 0.04, medium: 0.08, high: 0.16 } as const;
/** A rough GIF frame's bytes per pixel (line drawings on a plain background pack well). */
const GIF_BYTES_PER_PIXEL = 0.2;

const num = (v: unknown, lo: number, hi: number, d: number, whole = false) => {
  const x = typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : d;
  return whole ? Math.round(x) : x;
};
const oneOf = <T extends string>(v: unknown, list: readonly T[], d: T): T => (list.includes(v as T) ? (v as T) : d);

/** Settings read back from the preferences: each field checked, a missing or wrong one at its default. */
export function readExportSettings(raw: unknown): ExportSettings {
  const r = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const d = DEFAULT_EXPORT;
  return {
    format: oneOf(r.format, ["webm", "mp4", "gif"], d.format),
    size: oneOf(r.size, ["view", "720p", "1080p", "1440p", "4k", "custom"], d.size),
    width: num(r.width, 16, MAX_SIDE, d.width, true),
    height: num(r.height, 16, MAX_SIDE, d.height, true),
    fps: r.fps === null || r.fps === undefined ? null : num(r.fps, 1, 120, 30),
    quality: oneOf(r.quality, ["low", "medium", "high", "custom"], d.quality),
    bitrate: num(r.bitrate, 0.1, 200, d.bitrate),
    colors: num(r.colors, 2, 256, d.colors, true),
    dither: r.dither === true,
    skip: num(r.skip, 0, 30, d.skip, true),
    repeat: num(r.repeat, 0, 1000, d.repeat, true),
    timing: oneOf(r.timing, ["speed", "length"], d.timing),
    speed: num(r.speed, 0.001, 1000, d.speed),
    length: num(r.length, 0.1, 3600, d.length),
    cycles: num(r.cycles, 1, 100, d.cycles, true),
    background: oneOf(r.background, ["theme", "white", "black"], d.background),
    title: typeof r.title === "string" ? r.title.slice(0, 200) : d.title,
    stamp: r.stamp === true,
  };
}

/** The frame rate used: the one set, else 30 (GIF 15); a GIF's at most 50 (its delays are hundredths of a second). */
export function frameRate(s: ExportSettings): number {
  const fps = s.fps ?? (s.format === "gif" ? 15 : 30);
  return s.format === "gif" ? Math.min(50, fps) : fps;
}

/** The frame size: the view's own (`view`, pixels), a preset or the custom one; even sides for video. */
export function frameSize(s: ExportSettings, view: { width: number; height: number }): { width: number; height: number } {
  const [w, h] = s.size === "view" ? [view.width, view.height] : s.size === "custom" ? [s.width, s.height] : EXPORT_SIZES[s.size];
  const side = (x: number) => {
    const v = Math.min(MAX_SIDE, Math.max(16, Math.round(x)));
    return s.format === "gif" ? v : v - (v % 2);
  };
  return { width: side(w), height: side(h) };
}

/** The video bit rate, bits a second: the quality level's for this size and rate, or the one set. */
export function bitRate(s: ExportSettings, width: number, height: number, fps: number): number {
  if (s.quality === "custom") return Math.round(s.bitrate * 1e6);
  return Math.round(BITS_PER_PIXEL[s.quality] * width * height * fps);
}

/** What a frame draws: a history case's step (in its time order) at a case time, or a swing's phase (-1 to 1). */
export interface PlannedFrame {
  /** Seconds from the start of the file. */
  at: number;
  step?: number;
  time?: number;
  swing?: number;
}

export interface FramePlan {
  width: number;
  height: number;
  /** Frames a second of the file (a GIF's after its skipped frames). */
  fps: number;
  frames: PlannedFrame[];
  /** Seconds. */
  duration: number;
  /** The case's speed, times real time (a history case). */
  speed?: number;
  /** Estimated bytes. */
  bytes: number;
  /** Many frames or a large file: worth a warning. */
  large: boolean;
}

/** What is animated: a history case's steps (from `from` to `to` in time order), or a swing. */
export type Animation = { kind: "history"; frames: PlayFrame[]; from: number; to: number } | { kind: "swing" };

/** The frames of an export: their times, what each draws, the length and the file's estimated size. */
export function framePlan(s: ExportSettings, a: Animation, view: { width: number; height: number }): FramePlan {
  const { width, height } = frameSize(s, view);
  const fps = frameRate(s) / (s.format === "gif" ? s.skip + 1 : 1);
  const frames: PlannedFrame[] = [];
  let speed: number | undefined;
  if (a.kind === "history") {
    const from = Math.max(0, Math.min(a.frames.length - 1, a.from));
    const to = Math.max(from, Math.min(a.frames.length - 1, a.to));
    const range = a.frames.slice(from, to + 1);
    const [t0, t1] = [range[0]?.time ?? 0, range[range.length - 1]?.time ?? 0];
    const span = t1 - t0;
    speed = s.timing === "length" ? (span > 0 ? span / s.length : 1) : s.speed;
    const n = span > 0 ? Math.floor((span / speed) * fps + 1e-9) + 1 : 1;
    for (let i = 0; i < n; i++) {
      const time = Math.min(t1, t0 + (i / fps) * speed);
      frames.push({ at: i / fps, step: from + frameAt(range, time), time });
    }
  } else {
    // Whole cycles, the last frame before the first comes again (the file loops without a jump).
    const n = Math.max(1, Math.round(s.cycles * SWING_PERIOD * fps));
    for (let i = 0; i < n; i++) frames.push({ at: i / fps, swing: Math.cos((2 * Math.PI * i) / (SWING_PERIOD * fps)) });
  }
  const duration = frames.length / fps;
  const bytes = s.format === "gif" ? Math.round(width * height * frames.length * GIF_BYTES_PER_PIXEL) : Math.round((bitRate(s, width, height, fps) * duration) / 8);
  return { width, height, fps, frames, duration, ...(speed !== undefined ? { speed } : {}), bytes, large: bytes > LARGE_BYTES || frames.length > LARGE_FRAMES };
}

/** The fitted view at another frame shape: what the view shows stays in, the frame's longer way shows more. */
export function fittedHalf(half: { w: number; h: number }, aspect: number): { w: number; h: number } {
  return half.w / half.h > aspect ? { w: half.w, h: half.w / aspect } : { w: half.h * aspect, h: half.h };
}
