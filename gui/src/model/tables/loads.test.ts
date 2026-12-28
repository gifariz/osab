import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { frameLoadsTableDef, jointLoadsTableDef } from "./loads";

function sampleModel() {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 5, y: 0, z: 0 },
    ],
    materials: [{ id: "S", type: "steel", E: 200e6, nu: 0.3 }],
    sections: [{ id: "B1", A: 0.01, I33: 1e-4, I22: 1e-5, J: 1e-6 }],
    frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "B1" }],
    load_patterns: [
      {
        id: "DEAD",
        type: "dead",
        node_loads: [
          { node: "2", fz: -10 },
          { node: "2", fz: -10 }, // equal duplicate row stays a distinct positional row
        ],
        frame_loads: [{ type: "uniform", frame: "F1", dir: "Z", w: -5 }],
        area_loads: [],
      },
      { id: "LIVE", type: "live", node_loads: [], frame_loads: [], area_loads: [] },
    ],
  });
}

describe("jointLoads & frameLoads tables (STEP 17)", () => {
  it("keeps two equal joint load rows distinct, edits/moves one, adds and deletes", () => {
    const m = sampleModel();
    const rows = jointLoadsTableDef.rows(m);
    expect(rows.length).toBe(2);
    expect(rows[0].key).toBe("DEAD\x000");
    expect(rows[1].key).toBe("DEAD\x001");

    // Edit row 0 to move to LIVE with fx=15, delete row 1, add a new row on DEAD
    const res = applyTableChange(m, {
      table: "jointLoads",
      set: [{ key: "DEAD\x000", values: { pattern: "LIVE", fx: 15 } }],
      add: [{ pattern: "DEAD", node: "1", fz: -20 }],
      remove: ["DEAD\x001"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.load_patterns.find((p) => p.id === "DEAD")!.node_loads).toEqual([{ node: "1", fz: -20 }]);
    expect(res.model.load_patterns.find((p) => p.id === "LIVE")!.node_loads).toEqual([{ node: "2", fx: 15, fz: -10 }]);
  });

  it("edits uniform, adds trapezoidal and point frame loads, rejects invalid range/ref, and deletes", () => {
    const m = sampleModel();
    expect(frameLoadsTableDef.rows(m)[0]).toMatchObject({ key: "DEAD\x000", values: { frame: "F1", type: "uniform", w: -5 } });
    const bad = applyTableChange(m, {
      table: "frameLoads",
      set: [{ key: "DEAD\x000", values: { from: 4, to: 1 } }],
      add: [{ pattern: "DEAD", frame: "NOPE", type: "point", dir: "Z", p: -10, from: 2.5 }],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) {
      expect(bad.errors.length).toBe(2);
      expect(bad.errors[0]).toMatchObject({ key: "DEAD\x000", field: "to" });
      expect(bad.errors[1]).toMatchObject({ key: "add:0", field: "frame" });
    }

    const ok = applyTableChange(m, {
      table: "frameLoads",
      set: [{ key: "DEAD\x000", values: { w: -8 } }],
      add: [
        { pattern: "LIVE", frame: "F1", type: "trapezoidal", dir: "Z", w: -2, w2: -6, from: 1, to: 4 },
        { pattern: "LIVE", frame: "F1", type: "point", dir: "Z", p: -12, from: 2.5 },
      ],
      remove: [],
    });
    expect(ok.ok).toBe(true);
    if (!ok.ok) return;
    expect(ok.model.load_patterns.find((p) => p.id === "DEAD")!.frame_loads).toEqual([
      { type: "uniform", frame: "F1", dir: "Z", w: -8 },
    ]);
    expect(ok.model.load_patterns.find((p) => p.id === "LIVE")!.frame_loads).toEqual([
      { type: "trapezoidal", frame: "F1", dir: "Z", w1: -2, w2: -6, from: 1, to: 4 },
      { type: "point", frame: "F1", dir: "Z", p: -12, at: 2.5 },
    ]);

    const del = applyTableChange(ok.model, {
      table: "frameLoads",
      set: [],
      add: [],
      remove: ["LIVE\x000"],
    });
    expect(del.ok).toBe(true);
    if (del.ok) expect(del.model.load_patterns.find((p) => p.id === "LIVE")!.frame_loads.length).toBe(1);
  });
});
