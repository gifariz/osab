// Playing a history case's deformed shape (model/historyPlayback.ts): the steps played in time order (kept rows only
// where the others cannot be made), the step shown at a time, the clock with its speed and loop, and the one scale
// of the whole history from its Max and Min.

import { describe, expect, it } from "vitest";

import { advance, contourRanges, envelopePeak, frameAt, historyScale, packShape, playable, playFrames, stepContourValue, stepPeak, stepRanges, timeOf } from "../model/historyPlayback";
import { addNode, newModel } from "../model/ops";
import type { Model, Results, StepTable, Vec3 } from "../model/types";
import { decodeShape } from "../ipc/resultCases";
import { buildResultsScene, recolour } from "../scene/buildResultsScene";

const row = (number: number, time: number, kept = false) => ({ number, flags: kept ? 1 : 0, level: 0, time, stage: 0, substep: 0 });

// Rows as a table may give them: not in time order, some kept (snapshots).
const table: StepTable = { coordinate: "time", rows: [row(0, 0, true), row(2, 0.2), row(1, 0.1, true), row(3, 0.3), row(4, 0.4, true)] };

describe("the steps a history case plays", () => {
  it("are every saved row in time order, each with its row in the table", () => {
    expect(playFrames(table, false)).toEqual([
      { row: 0, number: 0, time: 0 },
      { row: 2, number: 1, time: 0.1 },
      { row: 1, number: 2, time: 0.2 },
      { row: 3, number: 3, time: 0.3 },
      { row: 4, number: 4, time: 0.4 },
    ]);
  });

  it("are only the kept rows where the others cannot be made", () => {
    expect(playFrames(table, true).map((f) => f.number)).toEqual([0, 1, 4]);
  });

  it("are a history case's (times), not a pushover's (levels) or a staged case's", () => {
    expect(playable({ steps: { coordinate: "time" } })).toBe(true);
    expect(playable({ steps: { coordinate: "level" } })).toBe(false);
    expect(playable({ steps: { coordinate: "stage" } })).toBe(false);
    expect(playable({})).toBe(false);
    expect(playable(undefined)).toBe(false);
  });
});

describe("the step shown at a time", () => {
  const frames = playFrames(table, false);
  it("is the last step at or before it", () => {
    expect(frameAt(frames, 0)).toBe(0);
    expect(frameAt(frames, 0.1)).toBe(1);
    expect(frameAt(frames, 0.15)).toBe(1);
    expect(frameAt(frames, 0.3999)).toBe(3);
    expect(frameAt(frames, 0.4)).toBe(4);
    expect(frameAt(frames, 9)).toBe(4);
  });
  it("is the first before the case starts, and none without steps", () => {
    expect(frameAt(frames, -1)).toBe(0);
    expect(frameAt([], 0)).toBe(-1);
    expect(timeOf(frames, 3)).toBe(0.3);
    expect(timeOf(frames, 99)).toBe(0.4);
  });
});

describe("the playback clock", () => {
  const frames = playFrames(table, false);
  it("moves the case time at the speed times the time played", () => {
    expect(advance(frames, 0, 0.05, 1, false).t).toBeCloseTo(0.05);
    expect(advance(frames, 0.1, 0.05, 2, false).t).toBeCloseTo(0.2);
    expect(advance(frames, 0.1, 0.1, 0.25, false).t).toBeCloseTo(0.125);
  });
  it("stops at the last step without a loop", () => {
    expect(advance(frames, 0.35, 0.1, 1, false)).toEqual({ t: 0.4, done: true });
  });
  it("goes on from the first step with a loop", () => {
    const r = advance(frames, 0.35, 0.1, 1, true);
    expect(r.done).toBe(false);
    expect(r.t).toBeCloseTo(0.05);
    expect(frameAt(frames, r.t)).toBe(0);
  });
  it("is deterministic: the same moves give the same steps", () => {
    const run = () => {
      let t = 0;
      const shown: number[] = [];
      for (let i = 0; i < 7; i++) {
        t = advance(frames, t, 1 / 16, 1, true).t;
        shown.push(frameAt(frames, t));
      }
      return shown;
    };
    expect(run()).toEqual(run());
    // 1/16 s a tick: 0.0625, 0.125, ... 0.375, then on from the start (0.0375).
    expect(run()).toEqual([0, 1, 1, 2, 3, 3, 0]);
  });
  it("stays put with one step, and ends at once without a loop", () => {
    const one = [{ row: 0, number: 0, time: 0 }];
    expect(advance(one, 0, 1, 1, false)).toEqual({ t: 0, done: true });
    expect(advance(one, 0, 1, 1, true)).toEqual({ t: 0, done: false });
  });
});

describe("the one scale of the whole history", () => {
  it("comes from the largest size of each direction at a joint over Max and Min", () => {
    const max = [{ node: "1", ux: 0.01, uy: 0, uz: 0 }, { node: "2", ux: 0.02, uy: 0.001, uz: 0 }];
    const min = [{ node: "1", ux: -0.03, uy: -0.04, uz: 0 }, { node: "2", ux: -0.01, uy: 0, uz: 0 }];
    expect(envelopePeak(max, min)).toBeCloseTo(0.05);
  });
  it("draws the peak at the usual share of the model's size, the same for every step", () => {
    expect(historyScale(10, 0.05, 1)).toBeCloseTo((0.08 * 10) / 0.05);
    expect(historyScale(10, 0.05, 2)).toBeCloseTo((2 * 0.08 * 10) / 0.05);
    expect(historyScale(10, 0, 1)).toBe(0);
  });
  it("is never smaller than needed: no step is bigger than the peak", () => {
    const max = [{ node: "1", ux: 0.03, uy: 0.04, uz: 0 }];
    const min = [{ node: "1", ux: -0.03, uy: -0.01, uz: 0 }];
    const step = packShape([{ node: "1", ux: -0.03, uy: 0.04, uz: 0, rx: 0, ry: 0, rz: 0 }], new Map([["1", 0]]));
    expect(stepPeak(step)).toBeLessThanOrEqual(envelopePeak(max, min) + 1e-9);
  });
});

describe("a step's values", () => {
  it("are six per joint in the playback's joint order, a joint missing at rest", () => {
    const u = packShape([{ node: "b", ux: 1, uy: 2, uz: 3, rx: 4, ry: 5, rz: 6 }, { node: "x", ux: 9, uy: 9, uz: 9, rx: 9, ry: 9, rz: 9 }], new Map([["a", 0], ["b", 1]]));
    expect([...u]).toEqual([0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6]);
  });
});

describe("the played shape", () => {
  // A beam between two joints, its history case shown (a kept step), the playback ready with its two joints.
  const model = (): Model => {
    let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });
    for (const p of [[0, 0, 3], [6, 0, 3]] as Vec3[]) m = addNode(m, p).model;
    const [a, b] = m.nodes.slice(-2).map((n) => n.id);
    m.frames.push({ id: "B1", type: "frame", nodes: [a, b], material: m.materials[0].id, section: m.sections[0].id });
    return m;
  };
  const m = model();
  const [a, b] = m.nodes.slice(-2).map((n) => n.id);
  const step = { id: "TH", step: 3, saved: { step: { snapshot: true } }, steps: { count: 10, coordinate: "time" }, displacements: [], reactions: [], frames: [], links: [] };
  const r = { title: "", units: m.units, notes: [], cases: [step] } as unknown as Results;
  const first = new Float32Array([0, 0, 0, 0, 0, 0, 0.01, 0, 0, 0, 0, 0]);
  const built = (cubic = false) =>
    buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "deformed", caseId: "TH|3", component: "M3", scale: 1, size: 10, showValues: false, tensionSide: true, cubic, history: { joints: [a, b], peak: 0.02, first } } as never);

  it("is drawn at rest, each point's displacement at the history's one scale as its motion", () => {
    const s = built();
    expect(s.scene.live).toBe(true);
    const k = historyScale(10, 0.02, 1);
    const line = s.scene.lines.find((l) => l.pick?.id === "B1")!;
    expect(line.a).toEqual([0, 0, 3]);
    expect(line.b).toEqual([6, 0, 3]);
    expect(line.motion![0]).toEqual([0, 0, 0]);
    expect(line.motion![1][0]).toBeCloseTo(0.01 * k);
    const dot = s.scene.points.find((x) => x.pick?.id === b)!;
    expect(dot.position).toEqual([6, 0, 3]);
    expect(dot.motion![0]).toBeCloseTo(0.01 * k);
  });

  it("takes another step's values into the same items (nothing built again)", () => {
    const s = built();
    const k = historyScale(10, 0.02, 1);
    const line = s.scene.lines.find((l) => l.pick?.id === "B1")!;
    s.play!(new Float32Array([0, 0.005, 0, 0, 0, 0, -0.02, 0, 0, 0, 0, 0]));
    expect(line.motion![0][1]).toBeCloseTo(0.005 * k);
    expect(line.motion![1][0]).toBeCloseTo(-0.02 * k);
    expect(s.scene.points.find((x) => x.pick?.id === a)!.motion![1]).toBeCloseTo(0.005 * k);
  });

  it("bends as cubic curves when asked, each step's curve from its ends' rotations", () => {
    const s = built(true);
    const k = historyScale(10, 0.02, 1);
    const curve = s.scene.lines.filter((l) => l.pick?.id === "B1");
    expect(curve.length).toBeGreaterThan(2);
    // A rotation about Y at end i bends the middle down (along -Z), the ends staying put.
    s.play!(new Float32Array([0, 0, 0, 0, 0.004, 0, 0, 0, 0, 0, 0, 0]));
    const mid = curve[Math.floor(curve.length / 2)].motion![0];
    expect(mid[2]).toBeLessThan(0);
    expect(curve[0].motion![0][2]).toBeCloseTo(0);
    expect(Math.abs(mid[2])).toBeLessThan(0.004 * 6 * k);
  });
});

describe("a step's values from the desktop app", () => {
  // Six values per joint after the 8-byte head.
  const bytes = (joints: number) => {
    const b = new ArrayBuffer(8 + 48 * joints);
    new Uint8Array(b).set(new TextEncoder().encode("OWB1"));
    new Float64Array(b, 8).set(Array.from({ length: 6 * joints }, (_, i) => i));
    return b;
  };
  it("are read joint by joint in the summary's order", () => {
    const s = decodeShape(bytes(2), ["a", "b"]);
    expect(s.map((d) => [d.node, d.ux, d.rz])).toEqual([["a", 0, 5], ["b", 6, 11]]);
  });
  it("are refused against another joint list (none at all: results without a load case gave an empty one)", () => {
    expect(() => decodeShape(bytes(3), [])).toThrow(/3 joints, the results 0/);
    expect(() => decodeShape(bytes(3), ["a", "b"])).toThrow(/3 joints, the results 2/);
  });
});

describe("a step the time slider made", () => {
  // Its displacements only (no frame results): the frames are drawn between their joints.
  let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });
  for (const p of [[0, 0, 3], [6, 0, 3]] as Vec3[]) m = addNode(m, p).model;
  const [a, b] = m.nodes.slice(-2).map((n) => n.id);
  m.frames.push({ id: "B1", type: "frame", nodes: [a, b], material: m.materials[0].id, section: m.sections[0].id });
  const d = (node: string, ux: number) => ({ node, ux, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 });
  const step = { id: "TH", step: 177, saved: { step: { snapshot: false } }, steps: { count: 880, coordinate: "time" }, displacements: [d(a, 0.01), d(b, 0.02)], reactions: [], frames: [], links: [], transient: true };
  const r = { title: "", units: m.units, notes: [], cases: [step] } as unknown as Results;
  it("draws its frames, moved by its joints' displacements", () => {
    const s = buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "deformed", caseId: "TH|177", component: "M3", scale: 1, size: 10, showValues: false, tensionSide: true } as never);
    const line = s.scene.lines.find((l) => l.pick?.id === "B1")!;
    expect(line).toBeDefined();
    const k = (0.08 * 10) / 0.02;
    expect(line.a[0]).toBeCloseTo(0.01 * k);
    expect(line.b[0]).toBeCloseTo(6 + 0.02 * k);
  });
});

describe("area contours while a history plays", () => {
  const u = new Float32Array([0.003, -0.004, 0, 0, 0, 0, -0.01, 0, 0.002, 0, 0, 0]);
  it("a step's value at a joint: its size or one direction", () => {
    expect(stepContourValue(u, 0, "U")).toBeCloseTo(0.005);
    expect(stepContourValue(u, 0, "UY")).toBeCloseTo(-0.004);
    expect(stepContourValue(u, 1, "UX")).toBeCloseTo(-0.01);
    expect(stepContourValue(u, 1, "UZ")).toBeCloseTo(0.002);
  });
  it("one range for the whole case from its Max and Min: a direction's least to largest, the size from 0", () => {
    const max = [{ node: "1", ux: 0.01, uy: 0.002, uz: 0 }, { node: "2", ux: 0.03, uy: 0, uz: 0.001 }];
    const min = [{ node: "1", ux: -0.02, uy: -0.004, uz: -0.001 }, { node: "2", ux: -0.01, uy: 0, uz: 0 }];
    const r = contourRanges(max, min);
    expect(r.UX).toEqual({ min: -0.02, max: 0.03 });
    expect(r.UY).toEqual({ min: -0.004, max: 0.002 });
    expect(r.UZ).toEqual({ min: -0.001, max: 0.001 });
    expect(r.U.min).toBe(0);
    expect(r.U.max).toBeCloseTo(Math.hypot(0.03, 0, 0.001));
    // Without a Max and Min: over the steps themselves.
    expect(stepRanges([u]).UX).toEqual({ min: expect.closeTo(-0.01), max: expect.closeTo(0.003) });
  });
  it("a step recolours each face: its corners' places on the fixed range, on every vertex", () => {
    const quad = { ramp: new Array(24).fill(0), corners: [0, 1, 1, 0], triangle: false };
    const tri = { ramp: new Array(12).fill(0), corners: [0, 1, 0], triangle: true };
    recolour(u, "UX", { min: -0.01, max: 0.01 }, [quad, tri]);
    const near = (a: number[], b: number[]) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i], 6));
    near(quad.ramp.slice(0, 4), [0.65, 0, 0, 0.65]);
    expect(quad.ramp.slice(20, 24)).toEqual(quad.ramp.slice(0, 4));
    near(tri.ramp.slice(0, 4), [0.65, 0, 0.65, 0.65]);
  });
  it("the played scene's contour faces take each step's colours, the legend fixed", () => {
    let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });
    for (const p of [[0, 0, 3], [6, 0, 3], [6, 4, 3], [0, 4, 3]] as Vec3[]) m = addNode(m, p).model;
    const ids = m.nodes.slice(-4).map((n) => n.id);
    m.area_sections.push({ id: "SL", type: "shell", material: m.materials[0].id, thickness: 0.2 } as never);
    m.areas.push({ id: "F1", nodes: ids, section: "SL" } as never);
    const step = { id: "TH", step: 3, saved: { step: { snapshot: true } }, steps: { count: 10, coordinate: "time" }, displacements: [], reactions: [], frames: [], links: [] };
    const r = { title: "", units: m.units, notes: [], cases: [step] } as unknown as Results;
    const ranges = { U: { min: 0, max: 0.02 }, UX: { min: -0.02, max: 0.02 }, UY: { min: 0, max: 0 }, UZ: { min: -0.02, max: 0.02 } };
    const zero = new Float32Array(24);
    const s = buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "deformed", caseId: "TH|3", component: "M3", scale: 1, size: 10, showValues: false, tensionSide: true, deformedContour: "UZ", history: { joints: ids, peak: 0.02, first: zero, ranges } } as never);
    expect(s.legend).toEqual({ min: -0.02, max: 0.02 });
    const face = s.scene.meshes.find((x) => x.contour)!;
    expect(face.contour!.ramp.slice(0, 4)).toEqual([0.5, 0.5, 0.5, 0.5]);
    const step2 = new Float32Array(24);
    step2[2] = -0.02;
    step2[6 + 2] = 0.02;
    s.play!(step2);
    face.contour!.ramp.slice(0, 4).forEach((v, i) => expect(v).toBeCloseTo([0, 1, 0.5, 0.5][i], 6));
    // The user's own range wins.
    const own = buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "deformed", caseId: "TH|3", component: "M3", scale: 1, size: 10, showValues: false, tensionSide: true, deformedContour: "UZ", contourRange: { min: -0.04, max: 0.04 }, history: { joints: ids, peak: 0.02, first: zero, ranges } } as never);
    expect(own.legend).toEqual({ min: -0.04, max: 0.04 });
  });
});
