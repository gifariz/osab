// Area contours on mode, buckled and swinging deformed shapes (scene/contourSwing.ts): the shape's own values, a range
// symmetric about 0 (0 up for the size), and the colours following the swing factor (value times factor).

import { describe, expect, it } from "vitest";

import { addNode, newModel } from "../model/ops";
import type { Model, Results, Vec3 } from "../model/types";
import { buildResultsScene } from "../scene/buildResultsScene";
import { swingContour, swingRamp, swingRange } from "../scene/contourSwing";

describe("the range of a swinging shape's contour", () => {
  it("is symmetric about 0 for a direction, 0 up for the size", () => {
    expect(swingRange([-0.2, 0.5, 0.1], "UX")).toEqual({ min: -0.5, max: 0.5 });
    expect(swingRange([0.3, 0.7], "U")).toEqual({ min: 0, max: 0.7 });
    expect(swingRange([], "UZ")).toEqual({ min: -0, max: 0 });
  });
});

describe("the colours following the swing", () => {
  // A value v on the range [min, max] sits at t = (v - min) / span; at swing factor f the value is f v.
  const place = (v: number, r: { min: number; max: number }) => (v - r.min) / (r.max - r.min);
  it("a direction: f v, so a half cycle mirrors the colours about the middle", () => {
    const r = { min: -2, max: 2 };
    const s = swingContour(r, "UX");
    for (const f of [1, 0.5, 0, -0.5, -1]) for (const v of [-2, -0.5, 0, 1, 2]) expect(swingRamp(place(v, r), f, s)).toBeCloseTo(place(f * v, r));
    expect(swingRamp(place(2, r), -1, s)).toBeCloseTo(0);
  });
  it("the size: |f| v, the same colours both ways", () => {
    const r = { min: 0, max: 3 };
    const s = swingContour(r, "U");
    for (const f of [1, 0.4, -0.4, -1]) for (const v of [0, 1, 3]) expect(swingRamp(place(v, r), f, s)).toBeCloseTo(place(Math.abs(f) * v, r));
  });
  it("the user's own range, not symmetric: still f v on it", () => {
    const r = { min: -1, max: 4 };
    const s = swingContour(r, "UY");
    expect(swingRamp(place(3, r), -0.5, s)).toBeCloseTo(place(-1.5, r));
  });
  it("at f = 1 (no swing) the colours are as built", () => {
    for (const c of ["U", "UX"] as const) expect(swingRamp(0.3, 1, swingContour({ min: c === "U" ? 0 : -1, max: 1 }, c))).toBeCloseTo(0.3);
  });
});

describe("contours on a mode shape", () => {
  // A 6 x 4 floor, one area; mode 1 moves its far edge along X.
  const model = (): Model => {
    let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });
    for (const p of [[0, 0, 3], [6, 0, 3], [6, 4, 3], [0, 4, 3]] as Vec3[]) m = addNode(m, p).model;
    const ids = m.nodes.slice(-4).map((n) => n.id);
    m.area_sections.push({ id: "SL", type: "shell-thin", material: m.materials[0].id, thickness: 0.2 } as never);
    m.areas.push({ id: "F1", nodes: ids, section: "SL" } as never);
    return m;
  };
  const m = model();
  const ids = m.nodes.slice(-4).map((n) => n.id);
  const ux = [0, 0.2, -0.4, 0];
  const shape = ids.map((node, i) => ({ node, ux: ux[i], uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }));
  const mode = { mode: 1, period: 1, frequency: 1, circular_frequency: 0, eigenvalue: 0, participation: [], mass_ratio: [], sum_mass_ratio: [], shape };
  const r = { title: "", units: m.units, notes: [], cases: [], modal: { id: "Modal", modes: [mode], masses: [], free_mass: [], centre_of_mass: [0, 0, 0] } } as unknown as Results;
  const built = (extra: object) => buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "modes", caseId: null, component: "M3", scale: 1, size: 10, modeNumber: 1, showValues: false, tensionSide: true, ...extra } as never);

  it("shows the shape's own values on a symmetric range, following the swing", () => {
    const s = built({ deformedContour: "UX" });
    expect(s.legend).toEqual({ min: -0.4, max: 0.4 });
    expect(s.contourSwing).toEqual({ size: false, low: -0.5 });
    const face = s.scene.meshes.find((x) => x.contour)!;
    // Corners' places on the range: 0 -> 0.5, 0.2 -> 0.75, -0.4 -> 0.
    expect(face.contour!.ramp.slice(0, 4).map((v) => Number(v.toFixed(6)))).toEqual([0.5, 0.75, 0, 0.5]);
    expect(face.motion).toBeDefined();
  });
  it("the size from 0; the user's own range wins; none without contours", () => {
    expect(built({ deformedContour: "U" }).legend).toEqual({ min: 0, max: 0.4 });
    expect(built({ deformedContour: "UX", contourRange: { min: -1, max: 1 } }).legend).toEqual({ min: -1, max: 1 });
    const plain = built({ deformedContour: "none" });
    expect(plain.legend).toBeUndefined();
    expect(plain.contourSwing).toBeUndefined();
  });
});

describe("contours on a swinging deformed shape", () => {
  let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });
  for (const p of [[0, 0, 3], [6, 0, 3], [6, 4, 3], [0, 4, 3]] as Vec3[]) m = addNode(m, p).model;
  const ids = m.nodes.slice(-4).map((n) => n.id);
  m.area_sections.push({ id: "SL", type: "shell-thin", material: m.materials[0].id, thickness: 0.2 } as never);
  m.areas.push({ id: "F1", nodes: ids, section: "SL" } as never);
  const uz = [-0.001, -0.003, -0.002, 0.0005];
  const c = { id: "DEAD", displacements: ids.map((node, i) => ({ node, ux: 0, uy: 0, uz: uz[i], rx: 0, ry: 0, rz: 0 })), reactions: [], frames: [], links: [] };
  const r = { title: "", units: m.units, notes: [], cases: [c] } as unknown as Results;
  const built = (animate: boolean) => buildResultsScene(m, r, { view: { kind: "3d", at: 0 }, mode: "deformed", caseId: "DEAD", component: "M3", scale: 1, size: 10, showValues: false, tensionSide: true, deformedContour: "UZ", animate } as never);
  it("still: the values shown; swinging: the whole swing's symmetric range, the colours following it", () => {
    expect(built(false).legend).toEqual({ min: -0.003, max: 0.0005 });
    expect(built(false).contourSwing).toBeUndefined();
    expect(built(true).legend).toEqual({ min: -0.003, max: 0.003 });
    expect(built(true).contourSwing).toEqual({ size: false, low: -0.5 });
  });
});
