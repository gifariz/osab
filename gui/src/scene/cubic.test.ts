import { describe, expect, it } from "vitest";

import { addFrame, addNode, newModel } from "../model/ops";
import { localAxes } from "../model/geometry";
import type { Disp, Model, Results, Vec3 } from "../model/types";
import { DEFAULT_PREFS, PREFS_VERSION, readShowUndeformed } from "../state/prefs";
import { buildResultsScene, swingable } from "./buildResultsScene";
import { CUBIC_SEGMENTS, cubicPoints } from "./cubic";

const disp = (d: Partial<Disp>): Disp => ({ ux: 0, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0, ...d });

describe("a frame piece as a cubic curve", () => {
  // A cantilever along +X fixed at x = 0 under a tip load P down: w(x) = -P x² (3L - x) / (6 EI), a cubic, so the
  // curve from the tip's deflection and rotation is exact. The tip's slope dw/dx = -P L² / (2 EI) is a rotation
  // ry = +P L² / (2 EI) (turning +X towards -Z).
  const [L, P, EI] = [4, 10, 2000];
  const w = (x: number) => (-P * x * x * (3 * L - x)) / (6 * EI);
  const tip = disp({ uz: w(L), ry: (P * L * L) / (2 * EI), ux: 0.001 });

  it("follows the closed form of a cantilever, the axial part linear", () => {
    const pts = cubicPoints([0, 0, 0], [L, 0, 0], disp({}), tip, 1);
    expect(pts).toHaveLength(CUBIC_SEGMENTS + 1);
    for (const [i, q] of pts.entries()) {
      const x = (L * i) / CUBIC_SEGMENTS;
      expect(q.d[2]).toBeCloseTo(w(x), 12);
      expect(q.d[0]).toBeCloseTo((0.001 * x) / L, 12);
      expect(q.p[0]).toBeCloseTo(x + q.d[0], 12);
      expect(q.d[1]).toBe(0);
    }
  });

  it("is the same curve for a member along another axis (the rule is the rotation times the axis)", () => {
    // Along +Y bending in Z: the tip's slope dw/dy = -P L² / (2 EI) is a rotation rx = -P L² / (2 EI).
    const pts = cubicPoints([0, 0, 0], [0, L, 0], disp({}), disp({ uz: w(L), rx: -(P * L * L) / (2 * EI) }), 1);
    for (const [i, q] of pts.entries()) expect(q.d[2]).toBeCloseTo(w((L * i) / CUBIC_SEGMENTS), 12);
  });

  it("at a bending release takes zero curvature there, in the released plane only; both ends released: straight", () => {
    // A beam along +X: local 2 is +Z, so M3 frees the bending along Z. End i turned (ry), end j moved down and turned.
    const axes: [Vec3, Vec3] = [[0, 0, 1], [0, -1, 0]];
    const [di, dj] = [disp({ ry: 0.002, uy: 0.01 }), disp({ uz: -0.02, ry: -0.001, rz: 0.003 })];
    const curvature = (q: { d: Vec3 }[], at: number, c: 1 | 2) => q[at - 1].d[c] - 2 * q[at].d[c] + q[at + 1].d[c];
    const one = cubicPoints([0, 0, 0], [L, 0, 0], di, dj, 1, 64, { axes, i: [], j: ["M3"] });
    // Along Z (released at j): the second difference at j falls to zero; along Y (not released) it is the joints' curve.
    expect(Math.abs(curvature(one, 63, 2))).toBeLessThan(1e-6);
    const free = cubicPoints([0, 0, 0], [L, 0, 0], di, dj, 1, 64);
    for (const [i, q] of one.entries()) expect(q.d[1]).toBeCloseTo(free[i].d[1], 14);
    const both = cubicPoints([0, 0, 0], [L, 0, 0], di, dj, 1, 8, { axes, i: ["M3"], j: ["M3"] });
    for (const [i, q] of both.entries()) expect(q.d[2]).toBeCloseTo((-0.02 * i) / 8, 14);
  });

  it("scales with the drawing factor, and a piece of no length is its two ends", () => {
    const [a, b] = [cubicPoints([0, 0, 0], [L, 0, 0], disp({}), tip, 1), cubicPoints([0, 0, 0], [L, 0, 0], disp({}), tip, 50)];
    for (let i = 0; i < a.length; i++) expect(b[i].d[2]).toBeCloseTo(50 * a[i].d[2], 10);
    expect(cubicPoints([1, 1, 1], [1, 1, 1], disp({ uz: 1 }), disp({ uz: 2 }), 1).map((q) => q.p)).toEqual([[1, 1, 2], [1, 1, 3]]);
  });
});

describe("cubic curves in the results scene", () => {
  const cantilever = (): Model => {
    let m = newModel({ xSpacings: [4], ySpacings: [], storyHeights: [4] });
    m = addNode(m, [0, 0, 4]).model;
    m = addNode(m, [4, 0, 4]).model;
    return addFrame(m, "1", "2", { type: "frame", material: "Steel", section: "FSEC1" }).model;
  };
  const tip = { node: "2", ux: 0, uy: 0, uz: -0.01, rx: 0, ry: 0.004, rz: 0 };
  const results = (): Results => ({
    title: "",
    units: { force: "kN", length: "m" },
    notes: [],
    cases: [
      {
        id: "Dead",
        displacements: [{ node: "1", ux: 0, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }, tip],
        reactions: [],
        frames: [{ element: "M1", nodes: ["1", "2"], length: 4, axes: localAxes([0, 0, 4], [4, 0, 4]), stations: [{ x: 0, P: 0, V2: 0, V3: 0, T: 0, M2: 0, M3: 0, ux: 0, uy: 0, uz: 0 }, { x: 4, P: 0, V2: 0, V3: 0, T: 0, M2: 0, M3: 0, ux: 0, uy: 0, uz: -0.01 }] }],
      },
    ],
    modal: { id: "Modal", modes: [{ mode: 1, period: 0.5, shape: [{ node: "1", ux: 0, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }, tip] }] } as never,
  });
  const opts = { view: { kind: "3d" as const, at: 0 }, caseId: "Dead", component: "M3" as const, scale: 1, showValues: false, tensionSide: true, size: 4 };
  const frameLines = (s: { lines: { pick?: { kind: string } }[] }) => s.lines.filter((l) => l.pick?.kind === "frame");

  it("draws a frame as 16 segments with it on, as the stations' straight line with it off", () => {
    expect(frameLines(buildResultsScene(cantilever(), results(), { ...opts, mode: "deformed" }).scene)).toHaveLength(1);
    expect(frameLines(buildResultsScene(cantilever(), results(), { ...opts, mode: "deformed", cubic: true }).scene)).toHaveLength(CUBIC_SEGMENTS);
  });

  it("carries each point's displacement for the animation only when the deformed shape is animated", () => {
    const moving = (o: { cubic?: boolean; animate?: boolean }) => buildResultsScene(cantilever(), results(), { ...opts, mode: "deformed", ...o }).scene;
    for (const cubic of [false, true]) {
      expect(frameLines(moving({ cubic })).every((l) => !("motion" in l))).toBe(true);
      const lines = frameLines(moving({ cubic, animate: true })) as unknown as { a: Vec3; motion: [Vec3, Vec3] }[];
      expect(lines.length).toBeGreaterThan(0);
      // The tip is drawn at its displacement from where it was (z = 4).
      const last = lines[lines.length - 1];
      expect(last.motion[1][2]).toBeLessThan(0);
    }
    expect(moving({ animate: true }).points.filter((p) => p.pick?.kind === "node").every((p) => p.motion)).toBe(true);
  });

  it("draws mode shapes as curves whose points swing with their own displacement", () => {
    const s = buildResultsScene(cantilever(), results(), { ...opts, mode: "modes", modeNumber: 1, cubic: true }).scene;
    const lines = frameLines(s) as unknown as { a: Vec3; motion: [Vec3, Vec3] }[];
    expect(lines).toHaveLength(CUBIC_SEGMENTS);
    // Midway the curve sags less than half the tip (fixed base, cubic), and its motion is where it is drawn from.
    const mid = lines[CUBIC_SEGMENTS / 2];
    expect(mid.motion[0][2]).toBeLessThan(0);
    expect(Math.abs(mid.motion[0][2])).toBeLessThan(Math.abs(lines[CUBIC_SEGMENTS - 1].motion[1][2]) / 2);
    expect(mid.a[2]).toBeCloseTo(4 + mid.motion[0][2], 12);
  });
});

describe("the deformed shape's animation", () => {
  it("swings one shape: not an envelope's maximum or minimum, nor a spectrum case's sizes", () => {
    const c = { id: "C", displacements: [], reactions: [], frames: [] };
    expect(swingable(c)).toBe(true);
    expect(swingable({ ...c, step: 2 })).toBe(true);
    expect(swingable({ ...c, step: "max" })).toBe(false);
    expect(swingable({ ...c, step: "min" })).toBe(false);
    expect(swingable({ ...c, spectrum: true })).toBe(false);
    expect(swingable(undefined)).toBe(false);
  });
});

describe("the defaults of the deformed shape's options", () => {
  it("show the shape alone, straight; a shown undeformed model saved before version 3 reads as hidden", () => {
    expect([DEFAULT_PREFS.showUndeformed, DEFAULT_PREFS.cubicCurve]).toEqual([false, false]);
    expect(readShowUndeformed({ showUndeformed: true, v: 2 })).toBe(false);
    expect(readShowUndeformed({ showUndeformed: true })).toBe(false);
    expect(readShowUndeformed({ showUndeformed: true, v: PREFS_VERSION })).toBe(true);
    expect(readShowUndeformed({ v: PREFS_VERSION })).toBe(false);
  });
});
