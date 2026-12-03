// Divide Frames: the pieces, their assignments and loads, and the same analysis results as the whole frame.

import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { beforeAll, describe, expect, it } from "vitest";

import { WasmSolver } from "../ipc/wasm";
import { divideFrames, insertionPiece, joinDistance, loadOnPiece, nonprismaticPiece } from "../model/frameEdit";
import { endOffsets } from "../model/offsets";
import { assignFrame, newModel, upsertSection } from "../model/ops";
import type { CaseResult, Frame, FrameLoad, Model, Results } from "../model/types";

/** A model of the new-model grid (x lines at 0, 6, 12; y at 0, 6; a story at 4) with these joints and frames. */
function model(nodes: [string, number, number, number][], frames: Partial<Frame>[]): Model {
  const m = newModel({ xSpacings: [6, 6], ySpacings: [6], storyHeights: [4] });
  m.nodes = nodes.map(([id, x, y, z]) => ({ id, x, y, z }));
  m.frames = frames.map((f, k) => ({ id: `M${k + 1}`, type: "frame", material: "Concrete", section: "FSEC1", nodes: ["1", "2"], ...f }) as Frame);
  return m;
}
const frame = (m: Model, id: string) => m.frames.find((f) => f.id === id)!;
const xyz = (m: Model, id: string) => {
  const n = m.nodes.find((x) => x.id === id)!;
  return [n.x, n.y, n.z];
};
const joints = (m: Model, f: Frame) => f.nodes.map((n) => xyz(m, n));

describe("Divide Frames into n pieces", () => {
  it("makes equal pieces in place of the frame, each with its assignments, the releases and given offsets at the frame's own ends", () => {
    const m = model(
      [["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 0, 6, 4]],
      [
        {
          label: "B1",
          angle: 30,
          modifiers: { I33: 0.5 },
          releases: { i: ["T"], j: ["M2", "M3"] },
          end_offsets: { i: 0.3, j: 0.4 },
          rigid_zone: 0.5,
          pier: "P1",
          cracking: false,
        },
        { nodes: ["1", "3"] },
      ],
    );
    m.groups = [{ id: "G", frames: ["M1", "M2"] }];
    const r = divideFrames(m, ["M1"], { kind: "count", n: 3 });
    expect(r.divided).toBe(1);
    expect(r.skipped).toEqual([]);
    expect(r.ids).toEqual(["M3", "M4", "M5"]);
    // The pieces take the frame's place in the list; the other frame stays.
    expect(r.model.frames.map((f) => f.id)).toEqual(["M3", "M4", "M5", "M2"]);
    expect(r.model.frames.slice(0, 3).map((f) => joints(r.model, f))).toEqual([
      [[0, 0, 4], [3, 0, 4]],
      [[3, 0, 4], [6, 0, 4]],
      [[6, 0, 4], [9, 0, 4]],
    ]);
    const [a, b, c] = ["M3", "M4", "M5"].map((id) => frame(r.model, id));
    for (const p of [a, b, c]) {
      expect(p).toMatchObject({ angle: 30, modifiers: { I33: 0.5 }, rigid_zone: 0.5, pier: "P1", cracking: false, section: "FSEC1", material: "Concrete" });
    }
    expect([a.releases, b.releases, c.releases]).toEqual([{ i: ["T"] }, undefined, { j: ["M2", "M3"] }]);
    expect([a.end_offsets, b.end_offsets, c.end_offsets]).toEqual([{ i: 0.3, j: 0 }, undefined, { i: 0, j: 0.4 }]);
    // New joints have no diaphragm of their own (they take their floors'); the groups hold the pieces.
    expect(r.model.nodes.slice(3)).toEqual([
      { id: "4", x: 3, y: 0, z: 4 },
      { id: "5", x: 6, y: 0, z: 4 },
    ]);
    expect(r.model.groups![0].frames).toEqual(["M3", "M4", "M5", "M2"]);
    // The original model is not changed.
    expect(m.frames.map((f) => f.id)).toEqual(["M1", "M2"]);
  });

  it("keeps automatic end offsets automatic on every piece: a piece ending at a column's top gets that column's offset", () => {
    // A beam over the top of a column at x = 4.5 (0.3 x 0.3: half its size, 0.15).
    const m = model(
      [["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 4.5, 0, 0], ["4", 4.5, 0, 4]],
      [{ end_offsets: "auto" }, { nodes: ["3", "4"], end_offsets: "auto" }],
    );
    expect(endOffsets(m).get("M1")).toEqual([0, 0]);
    const r = divideFrames(m, ["M1"], { kind: "crossings", frames: ["M1"], nodes: ["4"] });
    expect(r.model.frames.map((f) => [f.id, f.end_offsets])).toEqual([["M3", "auto"], ["M4", "auto"], ["M2", "auto"]]);
    const o = endOffsets(r.model);
    expect([o.get("M3"), o.get("M4")]).toEqual([[0, 0.15], [0.15, 0]]);
  });

  it("leaves a frame whole when a piece would lie wholly in a given end offset, or would repeat a frame", () => {
    const m = model([["1", 0, 0, 4], ["2", 9, 0, 4]], [{ end_offsets: { i: 3.5, j: 0 } }]);
    const r = divideFrames(m, ["M1"], { kind: "count", n: 3 });
    expect(r).toMatchObject({ divided: 0, skipped: ["M1"], ids: ["M1"] });
    expect(r.model.nodes).toHaveLength(2);
    // A frame already from joint 1 to the joint at x = 4.5.
    const d = model([["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 4.5, 0, 4]], [{}, { nodes: ["1", "3"] }]);
    const s = divideFrames(d, ["M1"], { kind: "count", n: 2 });
    expect(s).toMatchObject({ divided: 0, skipped: ["M1"] });
    expect(s.model.frames).toHaveLength(2);
    // Pieces shorter than the joining distance.
    const t = model([["1", 0, 0, 4], ["2", 0.0015, 0, 4]], [{}]);
    expect(divideFrames(t, ["M1"], { kind: "count", n: 2 })).toMatchObject({ divided: 0, skipped: ["M1"] });
  });

  it("puts joint offsets of the insertion point on the line between the frame's, a local offset along 1 at its ends only", () => {
    const ins = { point: 8, offset_i: [0.1, -0.2, 0] as [number, number, number], offset_j: [0, -0.1, 0.06] as [number, number, number], transform: true };
    expect(insertionPiece(ins, 0, 1 / 3, true, false)).toEqual({ point: 8, transform: true, offset_i: [0.1, -0.2, 0], offset_j: [0, -0.166666667, 0.02] });
    expect(insertionPiece(ins, 2 / 3, 1, false, true)).toEqual({ point: 8, transform: true, offset_i: [0, -0.133333333, 0.04], offset_j: [0, -0.1, 0.06] });
    // Global offsets: all three follow the line.
    expect(insertionPiece({ ...ins, global: true }, 0.5, 1, false, true).offset_i).toEqual([0.05, -0.15, 0.03]);
    // No offsets: none on the piece.
    expect(insertionPiece({ point: 2 }, 0.2, 0.4, false, false)).toEqual({ point: 2 });
  });
});

describe("Divide Frames: loads follow the pieces", () => {
  const on = (l: FrameLoad) => [0, 3, 6].map((s0, k) => loadOnPiece(l, s0, s0 + 3, 9, k === 0, k === 2, `P${k + 1}`));

  it("cuts a distributed load at the joints (from and to both given on a piece it covers in part), a trapezoidal one with its value on the line between its ends", () => {
    expect(on({ type: "uniform", frame: "M1", dir: "Z", w: -5 })).toEqual([1, 2, 3].map((k) => ({ type: "uniform", frame: `P${k}`, dir: "Z", w: -5 })));
    expect(on({ type: "uniform", frame: "M1", dir: "2", w: -5, from: 2, to: 7 })).toEqual([
      { type: "uniform", frame: "P1", dir: "2", w: -5, from: 2, to: 3 },
      { type: "uniform", frame: "P2", dir: "2", w: -5 },
      { type: "uniform", frame: "P3", dir: "2", w: -5, from: 0, to: 1 },
    ]);
    expect(on({ type: "uniform", frame: "M1", dir: "Z", w: -5, from: 3.5, to: 4 })).toEqual([null, { type: "uniform", frame: "P2", dir: "Z", w: -5, from: 0.5, to: 1 }, null]);
    expect(on({ type: "trapezoidal", frame: "M1", dir: "Z", w1: 0, w2: -9 })).toEqual([
      { type: "trapezoidal", frame: "P1", dir: "Z", w1: 0, w2: -3 },
      { type: "trapezoidal", frame: "P2", dir: "Z", w1: -3, w2: -6 },
      { type: "trapezoidal", frame: "P3", dir: "Z", w1: -6, w2: -9 },
    ]);
    expect(on({ type: "trapezoidal", frame: "M1", dir: "Z", w1: -2, w2: -8, from: 1.5, to: 7.5 })).toEqual([
      { type: "trapezoidal", frame: "P1", dir: "Z", w1: -2, w2: -3.5, from: 1.5, to: 3 },
      { type: "trapezoidal", frame: "P2", dir: "Z", w1: -3.5, w2: -6.5 },
      { type: "trapezoidal", frame: "P3", dir: "Z", w1: -6.5, w2: -8, from: 0, to: 1.5 },
    ]);
  });

  it("puts a point load on the piece it lies on: at a joint between pieces on the one before, at the ends on the end pieces", () => {
    const at = (x: number) => on({ type: "point", frame: "M1", dir: "Z", p: -7, at: x }).map((l) => (l && l.type === "point" ? [l.frame, l.at] : null));
    expect(at(0)).toEqual([["P1", 0], null, null]);
    expect(at(3)).toEqual([["P1", 3], null, null]);
    expect(at(4.5)).toEqual([null, ["P2", 1.5], null]);
    expect(at(6)).toEqual([null, ["P2", 3], null]);
    expect(at(9)).toEqual([null, null, ["P3", 3]]);
    expect(at(9.0005)).toEqual([null, null, ["P3", 3]]);
  });

  it("moves the loads of every pattern onto the pieces, in place", () => {
    const m = model([["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 0, 6, 4]], [{}, { nodes: ["1", "3"] }]);
    m.load_patterns[0].frame_loads = [
      { type: "uniform", frame: "M2", dir: "Z", w: -1 },
      { type: "uniform", frame: "M1", dir: "Z", w: -5 },
      { type: "point", frame: "M1", dir: "Z", p: -7, at: 3 },
    ];
    const r = divideFrames(m, ["M1"], { kind: "count", n: 3 });
    expect(r.model.load_patterns[0].frame_loads).toEqual([
      { type: "uniform", frame: "M2", dir: "Z", w: -1 },
      { type: "uniform", frame: "M3", dir: "Z", w: -5 },
      { type: "uniform", frame: "M4", dir: "Z", w: -5 },
      { type: "uniform", frame: "M5", dir: "Z", w: -5 },
      { type: "point", frame: "M3", dir: "Z", p: -7, at: 3 },
    ]);
  });
});

describe("Divide Frames at crossings and joints", () => {
  it("divides two crossing frames at one new joint", () => {
    const m = model([["1", 0, 3, 4], ["2", 6, 3, 4], ["3", 3, 0, 4], ["4", 3, 6, 4]], [{}, { nodes: ["3", "4"] }]);
    const r = divideFrames(m, ["M1", "M2"], { kind: "crossings", frames: ["M1", "M2"], nodes: [] });
    expect(r.divided).toBe(2);
    expect(r.model.frames).toHaveLength(4);
    expect(r.model.nodes.map((n) => n.id)).toEqual(["1", "2", "3", "4", "5"]);
    expect(xyz(r.model, "5")).toEqual([3, 3, 4]);
    expect(r.model.frames.every((f) => f.nodes.includes("5"))).toBe(true);
  });

  it("divides a girder where a selected beam ends on it, at the beam's own joint, and at selected joints within 1 mm of it", () => {
    // Beam M2 ends on the girder M1 at x = 3; joint 5 lies 0.5 mm beside the girder at x = 7, joint 6 2 mm beside it.
    const m = model(
      [["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 3, 0, 4], ["4", 3, 6, 4], ["5", 7, 0.0005, 4], ["6", 8, 0.002, 4]],
      [{}, { nodes: ["3", "4"] }],
    );
    const r = divideFrames(m, ["M1", "M2"], { kind: "crossings", frames: ["M1", "M2"], nodes: ["5", "6"] });
    expect(r.divided).toBe(1);
    expect(r.model.nodes).toHaveLength(6);
    expect(r.model.frames.filter((f) => f.id !== "M2").map((f) => f.nodes)).toEqual([
      ["1", "3"],
      ["3", "5"],
      ["5", "2"],
    ]);
    expect(frame(r.model, "M2").nodes).toEqual(["3", "4"]);
  });

  it("uses the joining distance of the model's length unit", () => {
    expect(joinDistance(model([], []))).toBe(0.001);
    const mm = model([], []);
    mm.units = { force: "N", length: "mm" };
    expect(joinDistance(mm)).toBe(1);
  });

  it("joins two frames crossing 0.5 mm apart at the point on the frame first in the model", () => {
    const m = model([["1", 0, 3, 4], ["2", 6, 3, 4], ["3", 3, 0, 4.0005], ["4", 3, 6, 4.0005]], [{}, { nodes: ["3", "4"] }]);
    const r = divideFrames(m, ["M2", "M1"], { kind: "crossings", frames: ["M1", "M2"], nodes: [] });
    expect(r.divided).toBe(2);
    expect(xyz(r.model, "5")).toEqual([3, 3, 4]);
    // 2 mm apart: not joined.
    const far = model([["1", 0, 3, 4], ["2", 6, 3, 4], ["3", 3, 0, 4.002], ["4", 3, 6, 4.002]], [{}, { nodes: ["3", "4"] }]);
    expect(divideFrames(far, ["M1", "M2"], { kind: "crossings", frames: ["M1", "M2"], nodes: [] }).divided).toBe(0);
  });

  it("divides a grid of 30 by 30 crossing beams at all 900 crossings", () => {
    const nodes: [string, number, number, number][] = [];
    const frames: Partial<Frame>[] = [];
    for (let k = 1; k <= 30; k++) {
      nodes.push([`x${k}a`, 0, k, 4], [`x${k}b`, 31, k, 4], [`y${k}a`, k, 0, 4], [`y${k}b`, k, 31, 4]);
      frames.push({ nodes: [`x${k}a`, `x${k}b`] }, { nodes: [`y${k}a`, `y${k}b`] });
    }
    const m = model(nodes, frames);
    const r = divideFrames(m, m.frames.map((f) => f.id), { kind: "crossings", frames: m.frames.map((f) => f.id), nodes: [] });
    expect(r.divided).toBe(60);
    expect(r.model.frames).toHaveLength(60 * 31);
    expect(r.model.nodes).toHaveLength(120 + 900);
  });

  it("uses a joint already at a break point", () => {
    const m = model([["1", 0, 0, 4], ["2", 9, 0, 4], ["3", 4.5, 0, 4]], [{}]);
    const r = divideFrames(m, ["M1"], { kind: "count", n: 2 });
    expect(r.model.nodes).toHaveLength(3);
    expect(r.model.frames.map((f) => f.nodes)).toEqual([
      ["1", "3"],
      ["3", "2"],
    ]);
  });
});

describe("Divide Frames at the visible grid lines", () => {
  it("breaks a beam where it crosses each visible grid line, not at hidden ones, and never a column", () => {
    const m = model([["1", 0, 3, 4], ["2", 12, 3, 4], ["3", 2, 0, 4], ["4", 2, 6, 4], ["5", 3, 3, 0], ["6", 3, 3, 4]], [{}, { nodes: ["3", "4"] }, { nodes: ["5", "6"] }]);
    const r = divideFrames(m, ["M1", "M2", "M3"], { kind: "grid" });
    // M1 along y = 3 crosses x = 6 only (its ends are on x = 0 and x = 12); M2 along x = 2 crosses no y line inside it
    // (y = 0 and 6 are its ends); the column is parallel to every grid plane.
    expect(r.divided).toBe(1);
    expect(r.model.frames.filter((f) => f.nodes.includes("1") || f.nodes.includes("2")).map((f) => joints(r.model, f))).toEqual([
      [[0, 3, 4], [6, 3, 4]],
      [[6, 3, 4], [12, 3, 4]],
    ]);
    // Line B hidden: nothing to break at.
    m.gui!.grid!.x[1].visible = false;
    expect(divideFrames(m, ["M1"], { kind: "grid" }).divided).toBe(0);
  });
});

describe("Divide Frames, trusses", () => {
  it("divides a truss into equal pieces only where joints already are", () => {
    const m = model([["1", 0, 0, 4], ["2", 9, 0, 4]], [{ type: "truss" }]);
    const r = divideFrames(m, ["M1"], { kind: "count", n: 2 });
    // A new joint at the middle would be held by nothing sideways: the truss stays whole.
    expect([r.divided, r.trusses, r.skipped]).toEqual([0, ["M1"], []]);
    expect(r.ids).toEqual(["M1"]);
    expect(r.model.nodes).toHaveLength(2);
    // With a joint already at the middle (a vertical's end, say) it is divided there.
    m.nodes.push({ id: "3", x: 4.5, y: 0, z: 4 });
    const at = divideFrames(m, ["M1"], { kind: "count", n: 2 });
    expect([at.divided, at.trusses]).toEqual([1, []]);
    expect(at.model.frames.map((f) => [f.type, ...f.nodes])).toEqual([
      ["truss", "1", "3"],
      ["truss", "3", "2"],
    ]);
    // Into three: one of the two break points has no joint, so it stays whole.
    expect(divideFrames(m, ["M1"], { kind: "count", n: 3 }).trusses).toEqual(["M1"]);
  });

  it("divides a truss at grid lines only where joints already are, whatever the order of the frames", () => {
    // A beam along y = 3 and a diagonal truss both cross grid line x = 6 at (6, 3): the beam's new joint there does not
    // count for the truss.
    const m = model(
      [["1", 0, 3, 4], ["2", 12, 3, 4], ["3", 3, 0, 4], ["4", 9, 6, 4]],
      [{}, { type: "truss", nodes: ["3", "4"] }],
    );
    for (const ids of [["M1", "M2"], ["M2", "M1"]]) {
      const r = divideFrames(m, ids, { kind: "grid" });
      expect([r.divided, r.trusses]).toEqual([1, ["M2"]]);
      expect(frame(r.model, "M2").nodes).toEqual(["3", "4"]);
    }
    const reversed = { ...m, frames: [m.frames[1], m.frames[0]] };
    expect(divideFrames(reversed, ["M1", "M2"], { kind: "grid" }).trusses).toEqual(["M2"]);
    // A joint already at (6, 3): the truss is divided there too.
    m.nodes.push({ id: "5", x: 6, y: 3, z: 4 });
    const r = divideFrames(m, ["M1", "M2"], { kind: "grid" });
    expect([r.divided, r.trusses]).toEqual([2, []]);
    expect(r.model.frames.filter((f) => f.type === "truss").map((f) => f.nodes)).toEqual([
      ["3", "5"],
      ["5", "4"],
    ]);
  });

  it("divides trusses at joints and crossings as any frame (the analysis joins them there anyway)", () => {
    const m = model([["1", 0, 3, 4], ["2", 9, 3, 4], ["3", 3, 0, 4], ["4", 3, 6, 4]], [{ type: "truss" }, { type: "truss", nodes: ["3", "4"] }]);
    const r = divideFrames(m, ["M1", "M2"], { kind: "crossings", frames: ["M1", "M2"], nodes: [] });
    expect([r.divided, r.trusses]).toEqual([2, []]);
    expect(r.model.frames).toHaveLength(4);
    expect(r.model.nodes).toHaveLength(5);
  });
});

// A divided frame gives the analysis results of the whole frame.
const wasmFile = fileURLToPath(new URL("../ipc/osab.wasm", import.meta.url));
let solver: WasmSolver;
beforeAll(async () => {
  if (!existsSync(wasmFile)) throw new Error("src/ipc/osab.wasm is missing. Build it first: npm run build:wasm");
  solver = await WasmSolver.load(readFileSync(wasmFile));
});

describe("a divided frame analyses as the whole frame", () => {
  const varying: Frame["insertion"] = { point: 8, offset_i: [0, -0.2, 0], offset_j: [0, -0.1, 0.05], transform: true };
  /** A portal: two fixed columns and a beam with offsets, a release, an insertion point and five loads. */
  function portal(insertion: Frame["insertion"]): Model {
    const m = model(
      [["1", 0, 0, 0], ["2", 0, 0, 4], ["3", 9, 0, 4], ["4", 9, 0, 0]],
      [
        { nodes: ["1", "2"] },
        { nodes: ["4", "3"] },
        { nodes: ["2", "3"], end_offsets: { i: 0.3, j: 0.4 }, rigid_zone: 0.5, releases: { j: ["M3"] }, modifiers: { I33: 0.5 }, insertion },
      ],
    );
    m.supports = [
      { node: "1", fix: "fixed" },
      { node: "4", fix: "fixed" },
    ];
    delete m.modal;
    m.load_patterns[1].frame_loads = [
      { type: "uniform", frame: "M3", dir: "Z", w: -10, from: 1, to: 6 },
      { type: "uniform", frame: "M3", dir: "2", w: -3 },
      { type: "trapezoidal", frame: "M3", dir: "Z", w1: -2, w2: -8, from: 0.5, to: 8 },
      { type: "point", frame: "M3", dir: "Z", p: -20, at: 4.5 },
      { type: "point", frame: "M3", dir: "X", p: 5, at: 3 },
    ];
    return m;
  }
  const run = (m: Model): CaseResult[] => {
    const reply = solver.call<Results>("analyze", m);
    expect(reply.error).toBeUndefined();
    return reply.ok!.cases;
  };
  const values = (cases: CaseResult[]) =>
    cases.flatMap((c) => [
      ...c.reactions.filter((r) => ["1", "4"].includes(r.node)).flatMap((r) => [r.fx, r.fy, r.fz, r.mx, r.my, r.mz]),
      ...c.displacements.filter((d) => ["2", "3"].includes(d.node)).flatMap((d) => [d.ux, d.uy, d.uz, d.rx, d.ry, d.rz]),
    ]);
  const same = (a: number[], b: number[]) => {
    const big = Math.max(...a.map(Math.abs));
    expect(b.length).toBe(a.length);
    expect(Math.max(...a.map((x, k) => Math.abs(x - b[k])))).toBeLessThan(1e-9 * big);
  };

  it.each([
    ["into 3", { kind: "count", n: 3 } as const],
    ["into 7", { kind: "count", n: 7 } as const],
    ["at the grid line", { kind: "grid" } as const],
  ])("%s: the same reactions and end displacements, self weight (Dead) and frame loads (Live)", (_name, spec) => {
    const m = portal({ point: 8, offset_i: [0, -0.2, 0.05], offset_j: [0, -0.2, 0.05], transform: true });
    const r = divideFrames(m, ["M3"], spec);
    expect(r.divided).toBe(1);
    same(values(run(m)), values(run(r.model)));
  });

  it("joint offsets that differ at the two ends: the same results as the analysis's own split at those joints", () => {
    // The analysis measures load distances along the member between its offset ends, a little longer than between
    // its joints here; joints in the mesh at x = 3 and 6 make it split the frame there itself.
    const m = portal(varying);
    const split = structuredClone(m);
    split.nodes.push({ id: "8", x: 3, y: 0, z: 4, in_mesh: true, special: true }, { id: "9", x: 6, y: 0, z: 4, in_mesh: true, special: true });
    same(values(run(split)), values(run(divideFrames(m, ["M3"], { kind: "count", n: 3 }).model)));
  });

  // A nonprismatic beam: the analysis's own split at joints along it keeps the variation (each piece its part), so
  // the divided frame gives the results of the frame split there by the analysis.
  it.each([
    ["given end offsets", { i: 0.3, j: 0.4 }],
    ["automatic end offsets", "auto"],
    ["no end offsets", undefined],
  ] as const)("a nonprismatic beam with %s: the same results as the analysis's own split", (_name, offsets) => {
    const m = withTaper(portal(undefined));
    const b = m.frames.find((f) => f.id === "M3")!;
    b.section = "TAPER";
    delete b.insertion;
    if (offsets) b.end_offsets = structuredClone(offsets) as Frame["end_offsets"];
    else delete b.end_offsets;
    const split = structuredClone(m);
    split.nodes.push({ id: "8", x: 3, y: 0, z: 4, in_mesh: true, special: true }, { id: "9", x: 6, y: 0, z: 4, in_mesh: true, special: true });
    const divided = divideFrames(m, ["M3"], { kind: "count", n: 3 });
    expect(divided.model.frames.filter((f) => divided.ids.includes(f.id)).every((f) => !!f.nonprismatic_part)).toBe(true);
    same(values(run(split)), values(run(divided.model)));
    // Not the same as pieces that each carry the whole variation (the part is what keeps it).
    const whole = structuredClone(divided.model);
    for (const f of whole.frames) delete f.nonprismatic_part;
    expect(values(run(whole))).not.toEqual(values(run(divided.model)));
    // A piece divided again: the analysis's split at all four joints.
    const again = divideFrames(divided.model, [divided.ids[1]], { kind: "count", n: 2 });
    split.nodes.push({ id: "10", x: 4.5, y: 0, z: 4, in_mesh: true, special: true });
    same(values(run(split)), values(run(again.model)));
  });
});

// A nonprismatic beam: a 0.3 x 0.3 section at end i growing to 0.3 x 0.6 at end j (E I33 by its cube root).
function withTaper(m: Model): Model {
  m.sections.push(
    { id: "DEEP", A: 0.18, I22: 0.00135, I33: 0.0054, J: 0.0037, depth: 0.6, width: 0.3 },
    { id: "TAPER", A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments: [{ start: "FSEC1", end: "DEEP", length: 2 }, { start: "DEEP", end: "DEEP", var_length: 1, ei33: "cubic" }] } } as unknown as Model["sections"][number],
  );
  return m;
}

describe("Divide Frames on a nonprismatic frame", () => {
  const beam = (offsets: Frame["end_offsets"]) =>
    withTaper(model([["1", 0, 0, 4], ["2", 9, 0, 4]], [{ section: "TAPER", end_offsets: offsets }]));

  it("gives each piece its part of the variation over the clear length, the given offsets' too", () => {
    const r = divideFrames(beam({ i: 0.3, j: 0.4 }), ["M1"], { kind: "count", n: 3 });
    const parts = r.model.frames.map((f) => f.nonprismatic_part!);
    const clear = 9 - 0.7;
    // Inside the offsets the share stays at the end (0 at end i, 1 at end j).
    const share = (s: number) => Math.min(Math.max((s - 0.3) / clear, 0), 1);
    parts.forEach((p, k) => {
      expect(p.from).toBeCloseTo(share(3 * k), 12);
      expect(p.to).toBeCloseTo(share(3 * k + 3), 12);
      expect(p.length).toBeCloseTo(clear, 12);
    });
    // A piece divided again works from its own part.
    const again = divideFrames(r.model, [r.ids[1]], { kind: "count", n: 2 });
    const mid = again.model.frames.filter((f) => again.ids.includes(f.id)).map((f) => f.nonprismatic_part!);
    expect(mid[0].from).toBeCloseTo(share(3), 12);
    expect(mid[0].to).toBeCloseTo(share(4.5), 12);
    expect(mid[1].to).toBeCloseTo(share(6), 12);
    expect(mid[1].length).toBeCloseTo(clear, 12);
  });

  it("a piece given a section that is not nonprismatic drops its part (the analysis would refuse it)", () => {
    const r = divideFrames(beam({ i: 0.3, j: 0.4 }), ["M1"], { kind: "count", n: 3 });
    const [a, b, c] = r.ids;
    const assigned = assignFrame(r.model, [a], { section: "FSEC1" });
    expect(frame(assigned, a)).not.toHaveProperty("nonprismatic_part");
    expect(frame(assigned, b).nonprismatic_part).toEqual(frame(r.model, b).nonprismatic_part);
    // Given another nonprismatic section, a piece keeps its part.
    expect(frame(assignFrame(r.model, [b], { section: "TAPER" }), b).nonprismatic_part).toEqual(frame(r.model, b).nonprismatic_part);
    // The nonprismatic section defined again with properties of its own: no frame keeps a part.
    const redefined = upsertSection(r.model, "TAPER", { id: "TAPER", A: 0.09, I22: 6.75e-4, I33: 6.75e-4, J: 1.1e-3 });
    expect([a, b, c].every((id) => !frame(redefined, id).nonprismatic_part)).toBe(true);
  });

  it("a prismatic frame's pieces get no part", () => {
    const m = withTaper(model([["1", 0, 0, 4], ["2", 9, 0, 4]], [{}]));
    expect(divideFrames(m, ["M1"], { kind: "count", n: 3 }).model.frames.every((f) => !f.nonprismatic_part)).toBe(true);
  });

  it("inside an end offset the share stays at the end; a part running backwards stays backwards", () => {
    const inOffset = nonprismaticPiece(undefined, 0, 0.2, 9, 0.3, 0.4);
    expect([inOffset.from, inOffset.to]).toEqual([0, 0]);
    expect(inOffset.length).toBeCloseTo(8.3, 12);
    const p = nonprismaticPiece({ from: 1, to: 0.5, length: 6 }, 0, 2, 4, 0, 0);
    expect(p).toEqual({ from: 1, to: 0.75, length: 6 });
    // Length 0 is the frame's own clear length.
    expect(nonprismaticPiece({ from: 0, to: 1, length: 0 }, 0, 2, 4, 0, 0).length).toBe(4);
  });
});
