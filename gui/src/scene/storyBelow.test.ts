import { describe, expect, it } from "vitest";

import { addAreaAt } from "../model/areaOps";
import { addFrame, addNode, gridOf, newModel } from "../model/ops";
import type { Model, Vec3 } from "../model/types";
import { buildModelScene } from "./buildModelScene";
import { joinCollinear, wallOutline } from "./storyBelow";

type P = [number, number];
const TOL = 1e-6;

/** Whether some outline edge passes through a point. */
function covers(edges: { a: P; b: P }[], p: P): boolean {
  return edges.some(({ a, b }) => {
    const ab: P = [b[0] - a[0], b[1] - a[1]];
    const ap: P = [p[0] - a[0], p[1] - a[1]];
    const l2 = ab[0] ** 2 + ab[1] ** 2;
    const s = (ap[0] * ab[0] + ap[1] * ab[1]) / l2;
    return s >= -1e-9 && s <= 1 + 1e-9 && Math.abs(ab[0] * ap[1] - ab[1] * ap[0]) / Math.sqrt(l2) < 1e-9;
  });
}

const wall = (a: P, b: P, t = 0.2, id = "W") => ({ a, b, t, ids: [id] });

describe("walls of the story below", () => {
  it("joins pieces on one line, touching or stacked, and keeps other lines apart", () => {
    const out = joinCollinear([wall([0, 0], [2, 0], 0.2, "W1"), wall([2, 0], [5, 0], 0.2, "W2"), wall([0, 0], [2, 0], 0.2, "W3"), wall([0, 1], [5, 1])], TOL);
    expect(out).toHaveLength(2);
    const long = out.find((w) => w.ids.includes("W1"))!;
    expect(long.ids.sort()).toEqual(["W1", "W2", "W3"]);
    expect([Math.min(long.a[0], long.b[0]), Math.max(long.a[0], long.b[0])]).toEqual([0, 5]);
  });

  it("does not join pieces of different thickness or with a gap", () => {
    expect(joinCollinear([wall([0, 0], [2, 0], 0.2), wall([2, 0], [5, 0], 0.3)], TOL)).toHaveLength(2);
    expect(joinCollinear([wall([0, 0], [2, 0]), wall([2.5, 0], [5, 0])], TOL)).toHaveLength(2);
  });

  it("closes an L corner: the outer faces meet, nothing is drawn inside", () => {
    const e = wallOutline([wall([0, 0], [4, 0]), wall([0, 0], [0, 4])], TOL);
    // Outer corner and faces.
    expect(covers(e, [-0.1, -0.1])).toBe(true);
    expect(covers(e, [0.05, -0.1])).toBe(true);
    expect(covers(e, [-0.1, 0.05])).toBe(true);
    // Inner faces up to the inner corner.
    expect(covers(e, [0.1, 1])).toBe(true);
    expect(covers(e, [1, 0.1])).toBe(true);
    expect(covers(e, [0.1, 0.1])).toBe(true);
    // Not the band edges inside the corner.
    expect(covers(e, [0, 0.1])).toBe(false);
    expect(covers(e, [0.1, 0])).toBe(false);
  });

  it("joins a T: the through wall's far face goes on, its near face stops at the other wall", () => {
    const e = wallOutline([wall([0, 0], [4, 0]), wall([2, 0], [2, 3])], TOL);
    expect(covers(e, [2, -0.1])).toBe(true);
    expect(covers(e, [2, 0.1])).toBe(false);
    expect(covers(e, [1.9, 0.5])).toBe(true);
    expect(covers(e, [2.1, 0.5])).toBe(true);
    expect(covers(e, [2, 0])).toBe(false);
  });

  it("crossing walls: no edges inside the crossing", () => {
    const e = wallOutline([wall([0, 0], [4, 0]), wall([2, -2], [2, 2])], TOL);
    expect(covers(e, [2, 0.1])).toBe(false);
    expect(covers(e, [2, -0.1])).toBe(false);
    expect(covers(e, [1.9, 0])).toBe(false);
    expect(covers(e, [1.9, 1])).toBe(true);
    expect(covers(e, [1, 0.1])).toBe(true);
  });

  it("a wall without thickness is its line", () => {
    expect(wallOutline([wall([0, 0], [4, 0], 0)], TOL)).toEqual([{ a: [0, 0], b: [4, 0], id: "W" }]);
  });
});

/** Stories Base 0 and Story1 4: a column at (0, 0) and a wall along y = 6, both in Story1. */
function oneStory(): Model {
  let m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
  for (const p of [
    [0, 0, 0],
    [0, 0, 4],
  ] as Vec3[])
    m = addNode(m, p).model;
  m = addFrame(m, "1", "2", { type: "frame", material: "Concrete", section: "FSEC1" }).model;
  return addAreaAt(m, [[0, 6, 0], [6, 6, 0], [6, 6, 4], [0, 6, 4]], "Wall1").model;
}

describe("plan views draw the story below", () => {
  const plan = (m: Model, at: number) => buildModelScene(m, { view: { kind: "plan", at }, selection: {}, highlight: {}, loadsPattern: null, dimmed: false }).scene;

  it("the column's section outline at its joint and the wall's band, at the plan's level", () => {
    const m = oneStory();
    const lines = plan(m, 4).lines;
    const col = lines.filter((l) => l.pick?.kind === "frame");
    expect(col).toHaveLength(4);
    for (const l of col) {
      expect(l.a[2]).toBe(4);
      expect(Math.max(Math.abs(l.a[0]), Math.abs(l.a[1]))).toBeCloseTo(0.15);
    }
    const w = lines.filter((l) => l.pick?.kind === "area");
    expect(w).toHaveLength(4);
    const ys = [...new Set(w.flatMap((l) => [l.a[1], l.b[1]]).map((y) => y.toFixed(6)))].sort();
    expect(ys).toEqual(["5.900000", "6.100000"]);
  });

  it("nothing below the lowest story", () => {
    expect(plan(oneStory(), 0).lines.filter((l) => l.pick)).toHaveLength(0);
  });
});

describe("plan levels", () => {
  it("a file without a grid steps through its own stories, not every height of its joints", () => {
    let m = newModel({ xSpacings: [], ySpacings: [], storyHeights: [] });
    for (const p of [
      [0, 0, 0],
      [0, 0, 1.5],
      [0, 0, 3],
    ] as Vec3[])
      m = addNode(m, p).model;
    m = { ...m, gui: { ...m.gui, grid: undefined }, stories: [{ id: "L1", z: 3 }, { id: "Base", z: 0 }] };
    expect(gridOf(m).stories).toEqual([{ label: "Base", z: 0 }, { label: "L1", z: 3 }]);
    expect(gridOf({ ...m, stories: undefined }).stories.map((s) => s.z)).toEqual([0, 1.5, 3]);
  });

  it("many joint positions: grid lines only where columns and walls stand, or none", () => {
    let m = newModel({ xSpacings: [], ySpacings: [], storyHeights: [] });
    // 60 floor joints at x = 0.1, 0.2, ... and two columns at x = 0 and 10, y = 0.
    for (let i = 1; i <= 60; i++) m = addNode(m, [i / 10, 1, 3]).model;
    for (const x of [0, 10]) {
      const a = addNode(m, [x, 0, 0]);
      const b = addNode(a.model, [x, 0, 3]);
      m = addFrame(b.model, a.id, b.id, { type: "frame", material: "Concrete", section: "FSEC1" }).model;
    }
    // A wall along y = 5 from x = 2 to 4.
    m = addAreaAt(m, [[2, 5, 0], [4, 5, 0], [4, 5, 3], [2, 5, 3]], "Wall1").model;
    m = { ...m, gui: { ...m.gui, grid: undefined } };
    const g = gridOf(m);
    expect(g.x.map((l) => l.coord)).toEqual([0, 2, 4, 10]);
    // Few y positions: every one.
    expect(g.y.map((l) => l.coord)).toEqual([0, 1, 5]);
    // Too many standing positions too: no lines.
    for (let i = 1; i <= 60; i++) {
      const a = addNode(m, [i / 10 + 20, 0, 0]);
      const b = addNode(a.model, [i / 10 + 20, 0, 3]);
      m = addFrame(b.model, a.id, b.id, { type: "frame", material: "Concrete", section: "FSEC1" }).model;
    }
    expect(gridOf(m).x).toEqual([]);
  });
});
