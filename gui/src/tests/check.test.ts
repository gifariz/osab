// Check Model on large models: the same answers as comparing every pair, found without comparing every pair.

import { describe, expect, it } from "vitest";
import { checkModelText as checkModel } from "./modelText";

import { samePointPairs } from "../model/check";
import { SAME_POINT, newModel, normalizeModel } from "../model/ops";
import { overlaps } from "../model/overlaps";
import type { Model, ModelNode } from "../model/types";

/** A floor of n x n squares on each of `levels` levels, with one extra square overlapping the first per level. */
function floors(n: number, levels: number): Model {
  const m = newModel({ xSpacings: [1], ySpacings: [1], storyHeights: [3] });
  const id = (i: number, j: number, k: number) => `${k}_${j}_${i}`;
  for (let k = 1; k <= levels; k++) {
    for (let j = 0; j <= n; j++) for (let i = 0; i <= n; i++) m.nodes.push({ id: id(i, j, k), x: i, y: j, z: 3 * k });
    for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) m.areas.push({ id: `A${k}_${j}_${i}`, nodes: [id(i, j, k), id(i + 1, j, k), id(i + 1, j + 1, k), id(i, j + 1, k)], section: "Slab1" });
    m.nodes.push({ id: `c${k}`, x: 0.5, y: 0.5, z: 3 * k }, { id: `d${k}`, x: 1.5, y: 0.5, z: 3 * k }, { id: `e${k}`, x: 1.5, y: 1.5, z: 3 * k }, { id: `f${k}`, x: 0.5, y: 1.5, z: 3 * k });
    m.areas.push({ id: `X${k}`, nodes: [`c${k}`, `d${k}`, `e${k}`, `f${k}`], section: "Slab1" });
  }
  return m;
}

describe("Check Model on many objects", () => {
  it("joints at the same point: the pairs of comparing every pair, in the same order", () => {
    const nodes: ModelNode[] = [];
    let seed = 7;
    const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 10;
    for (let i = 0; i < 400; i++) nodes.push({ id: `n${i}`, x: Math.round(rnd()), y: Math.round(rnd()), z: Math.round(rnd() / 5) });
    // Close pairs across a cell boundary.
    nodes.push({ id: "a", x: 2.0000004, y: 0, z: 0 }, { id: "b", x: 1.9999998, y: 0, z: 0 });
    const brute: [number, number][] = [];
    const d = (p: ModelNode, q: ModelNode) => Math.hypot(p.x - q.x, p.y - q.y, p.z - q.z);
    for (let i = 0; i < nodes.length; i++) for (let j = i + 1; j < nodes.length; j++) if (d(nodes[i], nodes[j]) <= SAME_POINT) brute.push([i, j]);
    expect(brute.length).toBeGreaterThan(10);
    expect(samePointPairs(nodes)).toEqual(brute);
  });

  it("overlapping areas: found on each level only, and a large model checks quickly", () => {
    const m = floors(30, 8);
    const over = overlaps(m);
    // The extra square overlaps four squares on each level, none across levels.
    expect(over).toHaveLength(4 * 8);
    expect(over.every((o) => o.a.slice(1).split("_")[0] === o.b.slice(1).split("_")[0] || o.b.startsWith("X"))).toBe(true);
    // Processor time, not time on the clock: other programs' work does not count, so a busy computer does not fail it.
    // The old check, comparing every pair, took 4.3 s on an 8,000-joint tower and this one 0.27 s (this model: 7,720).
    const t0 = process.cpuUsage();
    checkModel(m);
    const { user, system } = process.cpuUsage(t0);
    expect((user + system) / 1000).toBeLessThan(3000);
  }, 30_000);
});

describe("openings in no floor or wall", () => {
  // The mesh step's own test model (mesh/tests/loose_openings.rs): a 10 x 10 m floor at z = 3 with a hole H; E beside the
  // floor touching its edge x = 10, U at z = 6 where no floor is.
  function model(loose: boolean): Model {
    const nodes: ModelNode[] = [];
    const areas: { id: string; nodes: string[]; section?: string; opening?: boolean }[] = [];
    const corners = [[0, 0], [10, 0], [10, 10], [0, 10]];
    corners.forEach(([x, y], i) => nodes.push({ id: `t${i}`, x, y, z: 3 }));
    areas.push({ id: "F", nodes: ["t0", "t1", "t2", "t3"], section: "SLAB" });
    const opening = (id: string, z: number, poly: number[][]) => {
      poly.forEach(([x, y], k) => nodes.push({ id: `${id}${k}`, x, y, z }));
      areas.push({ id, nodes: poly.map((_, k) => `${id}${k}`), opening: true });
    };
    opening("H", 3, [[4, 4], [6, 4], [6, 6], [4, 6]]);
    if (loose) {
      opening("E", 3, [[10, 2], [12, 2], [12, 4], [10, 4]]);
      opening("U", 6, [[2, 2], [3, 2], [3, 3], [2, 3]]);
    }
    return normalizeModel({
      units: { force: "kN", length: "m" },
      materials: [{ id: "C", E: 25e6, nu: 0.2 }],
      area_sections: [{ id: "SLAB", type: "shell-thin", material: "C", thickness: 0.2 }],
      nodes,
      areas,
      mesh: { floor: "general", floor_size: 1 },
    });
  }

  it("are a warning listing them, as the mesh step's note (they cut nothing), not an error", () => {
    const issues = checkModel(model(true));
    // No error on any area (the model has no supports or load case: not this check's business).
    expect(issues.filter((i) => i.level === "error" && i.areas?.length)).toEqual([]);
    const loose = issues.filter((i) => /no floor or wall/.test(i.message));
    expect(loose).toEqual([{ level: "warning", message: "Openings that lie in no floor or wall (none under them, or only touching an edge) cut nothing: E, U.", areas: ["E", "U"] }]);
    // The opening in the floor is no such opening.
    expect(checkModel(model(false)).some((i) => /no floor or wall/.test(i.message))).toBe(false);
  });
});
