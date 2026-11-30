import { describe, expect, it } from "vitest";

import { areaOf } from "./area";
import { cutPolygon, divideAreasBy, mergeFloorAreas, planMerge } from "./areaCut";
import { addAreaAt, setAreaLoads } from "./areaOps";
import { addFrame, addNode, newModel } from "./ops";
import type { Model, Vec3 } from "./types";

const base = () => newModel({ xSpacings: [6, 6], ySpacings: [6], storyHeights: [4] });
const corners = (m: Model, id: string) => m.areas.find((a) => a.id === id)!.nodes.map((n) => m.nodes.find((x) => x.id === n)!).map((n) => [n.x, n.y, n.z] as Vec3);
const total = (m: Model) => m.areas.reduce((s, a) => s + areaOf(corners(m, a.id)), 0);

/** A floor at z = 4 with these plan corners, area loads of 3 on it. */
function floor(m: Model, pts: [number, number][]): { model: Model; id: string } {
  const r = addAreaAt(m, pts.map(([x, y]) => [x, y, 4] as Vec3), "Slab1");
  return { model: setAreaLoads(r.model, "Dead", [r.id], { dir: "Z", q: -3 }, "add"), id: r.id };
}

function beam(m: Model, a: Vec3, b: Vec3): { model: Model; id: string } {
  const na = addNode(m, a);
  const nb = addNode(na.model, b);
  return addFrame(nb.model, na.id, nb.id, { type: "frame", material: "Concrete", section: "FSEC1" });
}

describe("cutting a polygon along a line", () => {
  it("cuts a square in two and an L-shape where the line crosses it twice", () => {
    const sq: [number, number][] = [[0, 0], [4, 0], [4, 4], [0, 4]];
    const halves = cutPolygon(sq, [2, -1], [0, 1], () => true);
    expect(halves).toHaveLength(2);
    // An L whose arms the line y = 1 crosses once (one chord), and y = 3 inside the upright arm only.
    const L: [number, number][] = [[0, 0], [4, 0], [4, 2], [2, 2], [2, 4], [0, 4]];
    expect(cutPolygon(L, [-1, 1], [1, 0], () => true)).toHaveLength(2);
    expect(cutPolygon(L, [-1, 3], [1, 0], () => true)).toHaveLength(2);
    // A U shape: the line crosses both arms, two chords, three pieces.
    const U: [number, number][] = [[0, 0], [6, 0], [6, 4], [4, 4], [4, 2], [2, 2], [2, 4], [0, 4]];
    expect(cutPolygon(U, [-1, 3], [1, 0], () => true)).toHaveLength(3);
    // Only the chords the keep test accepts: the left arm's.
    expect(cutPolygon(U, [-1, 3], [1, 0], (_t0, t1) => t1 < 4)).toHaveLength(2);
    // Along an edge: no cut.
    expect(cutPolygon(sq, [0, 0], [1, 0], () => true)).toHaveLength(1);
  });
});

describe("Divide Areas", () => {
  it("cuts floors at selected frames: a beam across, a short one only when extended", () => {
    let { model: m, id } = floor(base(), [[0, 0], [12, 0], [12, 6], [0, 6]]);
    const across = beam(m, [6, 0, 4], [6, 6, 4]);
    m = across.model;
    const r = divideAreasBy(m, [id], { kind: "frames", frames: [across.id], extend: false });
    expect(r.divided).toBe(1);
    expect(r.ids).toHaveLength(2);
    expect(total(r.model)).toBeCloseTo(72);
    // Loads go with the pieces.
    expect(r.model.load_patterns.find((p) => p.id === "Dead")!.area_loads.map((l) => l.area).sort()).toEqual([...r.ids].sort());
    // A beam from the edge to the middle: not across, so no cut unless extended.
    const short = beam(m, [3, 0, 4], [3, 3, 4]);
    expect(divideAreasBy(short.model, [id], { kind: "frames", frames: [short.id], extend: false }).divided).toBe(0);
    const ext = divideAreasBy(short.model, [id], { kind: "frames", frames: [short.id], extend: true });
    expect(ext.ids).toHaveLength(2);
    expect(areaOf(corners(ext.model, ext.ids[0])) + areaOf(corners(ext.model, ext.ids[1]))).toBeCloseTo(72);
    // A frame out of the floor's plane does nothing.
    const col = beam(m, [6, 3, 0], [6, 3, 4]);
    expect(divideAreasBy(col.model, [id], { kind: "frames", frames: [col.id], extend: true }).divided).toBe(0);
  });

  it("cuts floors through selected joints at an angle", () => {
    const f = floor(base(), [[0, 0], [12, 0], [12, 6], [0, 6]]);
    const j = addNode(f.model, [4, 3, 4]);
    const r = divideAreasBy(j.model, [f.id], { kind: "joints", nodes: [j.id], angle: 90 });
    expect(r.ids).toHaveLength(2);
    const sizes = r.ids.map((id) => areaOf(corners(r.model, id))).sort((a, b) => a - b);
    expect(sizes[0]).toBeCloseTo(24);
    expect(sizes[1]).toBeCloseTo(48);
    // 45 degrees through (6, 3): from (3, 0) to (9, 6).
    const k = addNode(f.model, [6, 3, 4]);
    const d = divideAreasBy(k.model, [f.id], { kind: "joints", nodes: [k.id], angle: 45 });
    expect(d.ids).toHaveLength(2);
    expect(d.model.nodes.some((n) => Math.abs(n.x - 3) < 1e-9 && Math.abs(n.y) < 1e-9)).toBe(true);
  });

  it("divides quadrilaterals into n by m and at points on their edges", () => {
    const f = floor(base(), [[0, 0], [12, 0], [12, 6], [0, 6]]);
    expect(divideAreasBy(f.model, [f.id], { kind: "count", n1: 3, n2: 2 }).ids).toHaveLength(6);
    // The grid line at x = 6 crosses the floor's two long edges: two pieces.
    const g = divideAreasBy(f.model, [f.id], { kind: "points", grid: true, nodes: [], frames: [] });
    expect(g.ids).toHaveLength(2);
    expect(total(g.model)).toBeCloseTo(72);
    // A joint on an edge: a line to the matching point of the opposite edge.
    const j = addNode(f.model, [0, 2, 4]);
    const p = divideAreasBy(j.model, [f.id], { kind: "points", grid: false, nodes: [j.id], frames: [] });
    expect(p.ids).toHaveLength(2);
    expect(p.model.nodes.some((n) => Math.abs(n.x - 12) < 1e-9 && Math.abs(n.y - 2) < 1e-9)).toBe(true);
    // A triangle: the point joined to the opposite corner.
    const t = floor(base(), [[0, 0], [6, 0], [0, 6]]);
    const tj = addNode(t.model, [3, 0, 4]);
    const tr = divideAreasBy(tj.model, [t.id], { kind: "points", grid: false, nodes: [tj.id], frames: [] });
    expect(tr.ids).toHaveLength(2);
    expect(total(tr.model)).toBeCloseTo(18);
  });
});

describe("Merge Floor Areas", () => {
  it("merges floors that share edges, with one floor's assignments; T-joints count; joints left alone go", () => {
    let m = base();
    const a = floor(m, [[0, 0], [6, 0], [6, 6], [0, 6]]);
    m = a.model;
    // Two floors on the right of the first, so the first's right edge has a corner of the others in its middle.
    const b = floor(m, [[6, 0], [12, 0], [12, 3], [6, 3]]);
    m = b.model;
    const c = floor(m, [[6, 3], [12, 3], [12, 6], [6, 6]]);
    m = c.model;
    const plan = planMerge(m, [a.id, b.id, c.id], b.id);
    expect(plan.refused).toEqual([]);
    expect(plan.groups).toHaveLength(1);
    expect(plan.groups[0].from).toBe(b.id);
    const r = mergeFloorAreas(m, plan);
    expect(r.ids).toHaveLength(1);
    expect(r.model.areas).toHaveLength(1);
    expect(total(r.model)).toBeCloseTo(72);
    // Loads: the source floor's only.
    expect(r.model.load_patterns.find((p) => p.id === "Dead")!.area_loads).toEqual([{ area: r.ids[0], dir: "Z", q: -3 }]);
    // The joint at (12, 3) and (6, 3) stay as corners (on the outline / in a straight edge); none in the middle.
    expect(r.model.nodes.every((n) => r.model.areas[0].nodes.includes(n.id) || n.z !== 4 || r.model.frames.some((f) => f.nodes.includes(n.id)))).toBe(true);
  });

  it("leaves apart floors that share no edge and refuses a ring (a hole)", () => {
    let m = base();
    const a = floor(m, [[0, 0], [6, 0], [6, 6], [0, 6]]);
    m = a.model;
    const far = floor(m, [[20, 0], [26, 0], [26, 6], [20, 6]]);
    m = far.model;
    const plan = planMerge(m, [a.id, far.id]);
    expect(plan.groups).toEqual([]);
    expect(plan.alone.sort()).toEqual([a.id, far.id].sort());
    // Four floors round a hole.
    let r = base();
    const ids: string[] = [];
    for (const pts of [
      [[0, 0], [9, 0], [9, 3], [0, 3]],
      [[6, 3], [9, 3], [9, 9], [6, 9]],
      [[0, 6], [6, 6], [6, 9], [0, 9]],
      [[0, 3], [3, 3], [3, 6], [0, 6]],
    ] as [number, number][][]) {
      const f = floor(r, pts);
      r = f.model;
      ids.push(f.id);
    }
    const ring = planMerge(r, ids);
    expect(ring.groups).toEqual([]);
    expect(ring.refused[0].why).toBe("hole");
  });
});
