// Nonprismatic frames drawn from their segments' sections (View > Extrude, plan views) and their automatic end
// offsets, on benchmark B78's model: NP1 runs from R1 (0.8 deep, 0.3 wide) to R2 (0.4 deep, 0.3 wide).

import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { nonprismaticPieces, sectionDimsAt, segmentExtents } from "../model/nonprismatic";
import { endOffsets } from "../model/offsets";
import { normalizeModel, upsertSection } from "../model/ops";
import type { Frame, Model } from "../model/types";
import { blendFaces, frameEndFaces, frameSolid } from "./areas";

const model = (): Model =>
  normalizeModel(JSON.parse(readFileSync(new URL("../../../tests/benchmarks/b78_nonprismatic_sections/model.json", import.meta.url), "utf8")));
const sec = (m: Model, id: string) => m.sections.find((s) => s.id === id)!;
const frame = (m: Model, id: string) => m.frames.find((e) => e.id === id)!;

/** The highest z of a solid's corners at each x of `xs` (N1 runs along X from x 0 to 4 at z 3). */
function topAt(positions: number[], xs: number[]): number[] {
  const pts: [number, number, number][] = [];
  for (let k = 0; k < positions.length; k += 3) pts.push([positions[k], positions[k + 1], positions[k + 2]]);
  return xs.map((x) => Math.max(...pts.filter((p) => Math.abs(p[0] - x) < 1e-9).map((p) => p[2])));
}

describe("nonprismatic frames drawn", () => {
  it("segments over the clear length as the analysis places them", () => {
    const m = model();
    const ext = (id: string, total: number) => segmentExtents(m, sec(m, id).nonprismatic!, total).map((g) => [g.a.id, g.b.id, g.x0, g.x1]);
    expect(ext("NP3", 6)).toEqual([
      ["R1", "R2", 0, 1.5],
      ["R2", "R2", 1.5, 4.5],
      ["R2", "R1", 4.5, 6],
    ]);
    // Absolute lengths longer than the frame are scaled down; variable shares split the rest.
    expect(ext("NP3", 2).map((g) => g.slice(2))).toEqual([
      [0, 1],
      [1, 1],
      [1, 2],
    ]);
    expect(ext("NP5", 6).map((g) => g.slice(2))).toEqual([
      [0, 2],
      [2, 6],
    ]);
    // End offsets: constant inside them, the variation over the clear length between.
    const pieces = nonprismaticPieces(m, frame(m, "N1"), 4, [0.5, 0.5])!;
    expect(pieces.map((p) => [p.x0, p.x1, p.at0.t, p.at1.t])).toEqual([
      [0, 0.5, 0, 0],
      [0.5, 3.5, 0, 1],
      [3.5, 4, 1, 1],
    ]);
  });

  it("tapers from the start section to the end section", () => {
    const m = model();
    // Rectangles: 0.8 deep at joint i, 0.4 at joint j (no insertion point: centred); offsets keep their end's.
    const [i, j] = topAt(frameSolid(m, "N1", [0, 0]), [0, 4]);
    expect(i).toBeCloseTo(3.4, 12);
    expect(j).toBeCloseTo(3.2, 12);
    expect(topAt(frameSolid(m, "N1", [1, 1]), [0, 1, 3, 4])).toEqual([3.4, 3.4, 3.2, 3.2].map((z) => expect.closeTo(z, 12)));
    // A piece of the object carries its part of the variation: from the middle (0.6 deep) to the end.
    const half: Model = { ...m, frames: m.frames.map((e) => (e.id === "N1" ? { ...e, nonprismatic_part: { from: 0.5, to: 1, length: 4 } } : e)) };
    expect(topAt(frameSolid(half, "N1", [0, 0]), [0, 4])).toEqual([3.3, 3.2].map((z) => expect.closeTo(z, 12)));
    // Run backwards (drawn against the end order): R2 at joint i.
    const back: Model = { ...m, frames: m.frames.map((e) => (e.id === "N1" ? { ...e, nonprismatic_part: { from: 1, to: 0, length: 0 } } : e)) };
    expect(topAt(frameSolid(back, "N1", [0, 0]), [0, 4])).toEqual([3.2, 3.4].map((z) => expect.closeTo(z, 12)));
  });

  it("blends outlines point by point when they match, else their boxes", () => {
    let m = model();
    m = upsertSection(m, null, { id: "I1", A: 0.01, I22: 1e-5, I33: 1e-4, J: 1e-6 }, { type: "i", depth: 0.5, width: 0.2, flange: 0.02, web: 0.01 });
    m = upsertSection(m, null, { id: "I2", A: 0.01, I22: 1e-5, I33: 1e-4, J: 1e-6 }, { type: "i", depth: 0.3, width: 0.2, flange: 0.02, web: 0.01 });
    const span = (faces: ReturnType<typeof blendFaces>) => {
      const v = faces.flatMap((f) => f.outer.map((p) => p[1]));
      return [Math.min(...v), Math.max(...v), faces.reduce((n, f) => n + f.outer.length, 0)];
    };
    // Two I-sections: the I's own outline, 0.4 deep halfway.
    const ii = blendFaces(m, { a: sec(m, "I1"), b: sec(m, "I2"), t: 0.5 });
    expect(span(ii)[0]).toBeCloseTo(-0.2, 12);
    expect(span(ii)[1]).toBeCloseTo(0.2, 12);
    expect(span(ii)[2]).toBe(span(blendFaces(m, { a: sec(m, "I1"), b: sec(m, "I1"), t: 0 }))[2]);
    expect(span(ii)[2]).toBeGreaterThan(4);
    // A rectangle into an I: the boxes, 0.65 deep halfway.
    const ri = blendFaces(m, { a: sec(m, "R1"), b: sec(m, "I1"), t: 0.5 });
    expect(span(ri).map((x) => +x.toFixed(12))).toEqual([-0.325, 0.325, 4]);
  });

  it("a column's section at its end: plan outline and a beam's automatic end offset", () => {
    const m = model();
    // A nonprismatic column under joint N1A: R1 at its foot, R2 at its top; beam N1 on it, automatic end offsets.
    m.nodes.push({ id: "G", x: 0, y: 0, z: 0 });
    const col: Frame = { id: "COL", type: "frame", nodes: ["G", "N1A"], material: frame(m, "N1").material, section: "NP1" };
    m.frames.push(col);
    frame(m, "N1").end_offsets = "auto";
    col.end_offsets = "auto";
    expect(sectionDimsAt(m, col, 1)).toEqual([0.4, 0.3]);
    expect(sectionDimsAt(m, col, 0)).toEqual([0.8, 0.3]);
    // The beam takes half the column's depth at its top (R2: 0.2, not R1's 0.4); the column gets none from a
    // nonprismatic beam (it has no depth of its own), as in the analysis.
    const offs = endOffsets(m);
    expect(offs.get("N1")![0]).toBeCloseTo(0.2, 12);
    expect(offs.get("COL")).toEqual([0, 0]);
    // The plan outline at the column's top: R2's 0.4 x 0.3.
    const top = frameEndFaces(m, col, 1, [0, 0]).flatMap((f) => f.outer);
    const ext = (k: 0 | 1) => Math.max(...top.map((p) => p[k])) - Math.min(...top.map((p) => p[k]));
    expect([ext(0), ext(1)].map((x) => +x.toFixed(12))).toEqual([0.3, 0.4]);
  });
});
