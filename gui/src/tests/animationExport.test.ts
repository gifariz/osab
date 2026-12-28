// Exporting an animation (model/animationExport.ts): the settings read back from the preferences, and the frame
// plan they give: frame count, every frame's time and what it draws, sizes, the length and the file's estimate.

import { describe, expect, it } from "vitest";

import { DEFAULT_EXPORT, SWING_PERIOD, bitRate, fittedHalf, framePlan, frameRate, frameSize, readExportSettings, type ExportSettings } from "../model/animationExport";
import type { PlayFrame } from "../model/historyPlayback";

const view = { width: 1001, height: 600 };
const set = (p: Partial<ExportSettings>): ExportSettings => ({ ...DEFAULT_EXPORT, ...p });
// A history's steps every 0.1 s from 0 to 2 s.
const steps: PlayFrame[] = Array.from({ length: 21 }, (_, i) => ({ row: i, number: i, time: i / 10 }));

describe("the export settings", () => {
  it("come back from the preferences checked, a missing or wrong field at its default", () => {
    expect(readExportSettings(undefined)).toEqual(DEFAULT_EXPORT);
    expect(readExportSettings({ format: "avi", fps: 0, colors: 999, width: 5, title: 7, dither: "yes" })).toEqual({ ...DEFAULT_EXPORT, fps: 1, colors: 256, width: 16 });
    const mine = set({ format: "gif", size: "custom", width: 800, height: 450, fps: 12, colors: 64, dither: true, skip: 1, repeat: 3, timing: "length", length: 5, cycles: 3, background: "white", title: "Tower", stamp: true });
    expect(readExportSettings(JSON.parse(JSON.stringify(mine)))).toEqual(mine);
  });

  it("frame rate: 30, or 15 for a GIF, unless set; a GIF's at most 50", () => {
    expect(frameRate(set({}))).toBe(30);
    expect(frameRate(set({ format: "gif" }))).toBe(15);
    expect(frameRate(set({ fps: 24 }))).toBe(24);
    expect(frameRate(set({ format: "gif", fps: 60 }))).toBe(50);
  });

  it("size: the view's, a preset or a custom one; even sides for video", () => {
    expect(frameSize(set({}), view)).toEqual({ width: 1000, height: 600 });
    expect(frameSize(set({ format: "gif" }), view)).toEqual({ width: 1001, height: 600 });
    expect(frameSize(set({ size: "720p" }), view)).toEqual({ width: 1280, height: 720 });
    expect(frameSize(set({ size: "4k" }), view)).toEqual({ width: 3840, height: 2160 });
    expect(frameSize(set({ size: "custom", width: 801, height: 451 }), view)).toEqual({ width: 800, height: 450 });
    expect(frameSize(set({ size: "custom", width: 99999, height: 1 }), view)).toEqual({ width: 7680, height: 16 });
  });

  it("bit rate: by quality for the size and rate, or the one set", () => {
    expect(bitRate(set({}), 1920, 1080, 30)).toBe(Math.round(0.08 * 1920 * 1080 * 30));
    expect(bitRate(set({ quality: "high" }), 100, 100, 10)).toBe(16000);
    expect(bitRate(set({ quality: "custom", bitrate: 2.5 }), 1, 1, 1)).toBe(2_500_000);
  });
});

describe("the frame plan of a history case", () => {
  it("at real speed: a frame every 1/fps second of the case, each drawing the step at its time", () => {
    const p = framePlan(set({ fps: 10 }), { kind: "history", frames: steps, from: 0, to: 20 }, view);
    expect(p.frames.length).toBe(21);
    expect(p.duration).toBeCloseTo(2.1);
    expect(p.speed).toBe(1);
    expect(p.frames.map((f) => f.step)).toEqual(steps.map((_, i) => i));
    expect(p.frames[5]).toEqual({ at: 0.5, step: 5, time: 0.5 });
  });

  it("over a step range, at a speed: steps skipped when faster, repeated when slower", () => {
    const fast = framePlan(set({ fps: 10, speed: 2 }), { kind: "history", frames: steps, from: 4, to: 12 }, view);
    expect(fast.frames.map((f) => f.step)).toEqual([4, 6, 8, 10, 12]);
    const slow = framePlan(set({ fps: 10, speed: 0.5 }), { kind: "history", frames: steps, from: 4, to: 6 }, view);
    expect(slow.frames.map((f) => f.step)).toEqual([4, 4, 5, 5, 6]);
  });

  it("in a total length: the speed that fits the range into it", () => {
    const p = framePlan(set({ fps: 30, timing: "length", length: 4 }), { kind: "history", frames: steps, from: 0, to: 20 }, view);
    expect(p.speed).toBeCloseTo(0.5);
    expect(p.frames.length).toBe(121);
    expect(p.frames[p.frames.length - 1].step).toBe(20);
  });

  it("a GIF's skipped frames lower its rate", () => {
    const p = framePlan(set({ format: "gif", fps: 20, skip: 1 }), { kind: "history", frames: steps, from: 0, to: 20 }, view);
    expect(p.fps).toBe(10);
    expect(p.frames.length).toBe(21);
  });

  it("one step only: one frame", () => {
    expect(framePlan(set({}), { kind: "history", frames: steps, from: 3, to: 3 }, view).frames).toEqual([{ at: 0, step: 3, time: 0.3 }]);
  });
});

describe("the frame plan of a swing", () => {
  it("whole cycles, the last frame just before the first comes again", () => {
    const p = framePlan(set({ fps: 30, cycles: 2 }), { kind: "swing" }, view);
    expect(p.frames.length).toBe(Math.round(2 * SWING_PERIOD * 30));
    expect(p.frames[0].swing).toBe(1);
    expect(p.frames[24].swing).toBeCloseTo(-1);
    expect(p.frames[47].swing).toBeLessThan(1);
    expect(p.duration).toBeCloseTo(2 * SWING_PERIOD);
  });
});

describe("the size estimate", () => {
  it("video: bit rate times length; GIF: by pixels and frames; large ones flagged", () => {
    const v = framePlan(set({ size: "1080p", fps: 30 }), { kind: "swing" }, view);
    expect(v.bytes).toBe(Math.round((bitRate(set({}), 1920, 1080, 30) * v.duration) / 8));
    expect(v.large).toBe(false);
    const g = framePlan(set({ format: "gif", size: "4k", fps: 30, cycles: 20 }), { kind: "swing" }, view);
    expect(g.large).toBe(true);
  });
});

describe("the fitted view", () => {
  it("keeps what the view shows: a wider frame shows more across, a narrower one more up and down", () => {
    expect(fittedHalf({ w: 2, h: 1 }, 4)).toEqual({ w: 4, h: 1 });
    expect(fittedHalf({ w: 2, h: 1 }, 1)).toEqual({ w: 2, h: 2 });
  });
});
