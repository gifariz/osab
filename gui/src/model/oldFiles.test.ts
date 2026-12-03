// Files written before load patterns (loads on the cases) and files the analysis wrote (frames split by its mesh
// step): each case's cracked settings and stated type are kept, and a frame piece's frame object (`object`), which
// Divide keeps, Merge compares and Replicate's copies drop. Probe g3e, read this way, gives the file's own results
// (gui/src/model/outputStations.test.ts).

import { describe, expect, it } from "vitest";
import { savedFile } from "./test/savedFile";

import { replicateObjects, type ObjectSet } from "./edit";
import { divideFrames } from "./frameEdit";
import { mergeFrames } from "./frameMerge";
import { newModel, normalizeModel } from "./ops";
import type { Frame, Model } from "./types";

describe("a file written before load patterns", () => {
  it("keeps each case's cracked settings, and the type a case gives (else the one guessed from its name)", () => {
    const m = normalizeModel({
      nodes: [{ id: 1 }],
      load_cases: [
        { id: "DEAD", self_weight: 1 },
        { id: "LL", type: "live", node_loads: [{ node: 1, fz: -2 }] },
        { id: "LL2", node_loads: [{ node: 1, fz: -1 }] },
        { id: "Live roof", type: "nonsense" },
        { id: "W", type: "wind" },
        { id: "NL", self_weight: 1, cracked: { tolerance: 1e-6, max_iterations: 2 } },
      ],
    });
    expect(m.load_patterns.map((p) => [p.id, p.type])).toEqual([
      ["DEAD", "dead"],
      ["LL", "live"],
      ["LL2", "other"],
      ["Live roof", "live"],
      ["W", "wind"],
      ["NL", "dead"],
    ]);
    expect(m.load_cases.map((c) => [c.id, c.loads, c.cracked ?? null])).toEqual([
      ["DEAD", [{ pattern: "DEAD", scale: 1 }], null],
      ["LL", [{ pattern: "LL", scale: 1 }], null],
      ["LL2", [{ pattern: "LL2", scale: 1 }], null],
      ["Live roof", [{ pattern: "Live roof", scale: 1 }], null],
      ["W", [{ pattern: "W", scale: 1 }], null],
      ["NL", [{ pattern: "NL", scale: 1 }], { tolerance: 1e-6, max_iterations: 2 }],
    ]);
    // Saved and opened again (now with patterns): the same.
    expect(normalizeModel(savedFile(m))).toEqual(m);
  });
});

/** Joints 1 (0,0,4), 2 (6,0,4), 3 (12,0,4); pieces M1 (1-2) and M2 (2-3) of frame object B1, M3 (1-2) of none. */
function pieces(): Model {
  const m = newModel({ xSpacings: [6, 6], ySpacings: [6], storyHeights: [4] });
  m.nodes = [
    { id: "1", x: 0, y: 0, z: 4 },
    { id: "2", x: 6, y: 0, z: 4 },
    { id: "3", x: 12, y: 0, z: 4 },
  ];
  const f = (id: string, nodes: [string, string], object?: string): Frame => ({ id, type: "frame", nodes, material: "Concrete", section: "FSEC1", ...(object ? { object } : {}) });
  m.frames = [f("M1", ["1", "2"], "B1"), f("M2", ["2", "3"], "B1")];
  return m;
}
const sel = (o: Partial<ObjectSet>): ObjectSet => ({ nodes: [], frames: [], links: [], areas: [], ...o });

describe("a frame piece's frame object", () => {
  it("is kept on open and save, by Divide and Merge; Merge joins only pieces of the same object; Replicate's copies get none", () => {
    const m = normalizeModel(savedFile(pieces()));
    expect(m.frames.map((f) => f.object)).toEqual(["B1", "B1"]);
    const d = divideFrames(m, ["M1"], { kind: "count", n: 2 });
    expect(d.model.frames.filter((f) => d.ids.includes(f.id)).map((f) => f.object)).toEqual(["B1", "B1"]);
    const one = mergeFrames(m, ["M1", "M2"]);
    expect(one.merged).toBe(1);
    expect(one.model.frames.find((f) => f.id === one.ids[0])!.object).toBe("B1");
    const other = structuredClone(m);
    other.frames[1].object = "B2";
    expect(mergeFrames(other, ["M1", "M2"]).merged).toBe(0);
    const r = replicateObjects(m, sel({ frames: ["M1"] }), { kind: "linear", offset: [0, 6, 0], copies: 1 });
    const copy = r.model.frames.find((f) => r.created.frames.includes(f.id))!;
    expect("object" in copy).toBe(false);
    expect(r.model.frames.find((f) => f.id === "M1")!.object).toBe("B1");
  });
});
