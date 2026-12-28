import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { areaLoadsTableDef, areasTableDef } from "./areas";

function sampleModel() {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 4, y: 0, z: 0 },
      { id: "3", x: 4, y: 4, z: 0 },
      { id: "4", x: 0, y: 4, z: 0 },
    ],
    materials: [{ id: "CONC", type: "concrete", E: 30e6, nu: 0.2 }],
    area_sections: [
      { id: "S150", type: "shell-thin", material: "CONC", thickness: 0.15 },
      { id: "S200", type: "shell-thin", material: "CONC", thickness: 0.2 },
    ],
    diaphragms: [{ id: "D1", type: "rigid" }],
    areas: [
      { id: "A1", nodes: ["1", "2", "3", "4"], section: "S150" },
      { id: "A2", nodes: ["1", "2", "3", "4"], section: "S150" },
    ],
    load_patterns: [
      { id: "DEAD", type: "dead", node_loads: [], frame_loads: [], area_loads: [{ area: "A1", dir: "Z", q: -3 }] },
      { id: "LIVE", type: "live", node_loads: [], frame_loads: [], area_loads: [] },
    ],
  });
}

describe("areas & areaLoads tables (STEP 18)", () => {
  it("edits section/angle/diaphragm, renames, deletes, and rejects unknown section in areas", () => {
    const m = sampleModel();
    expect(areasTableDef.rows(m)[0]).toMatchObject({
      key: "A1",
      values: { name: "A1", corners: "1, 2, 3, 4", section: "S150", angle: 0, diaphragm: "" },
    });

    const bad = applyTableChange(m, {
      table: "areas",
      set: [{ key: "A1", values: { section: "NOPE" } }],
      add: [],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.errors[0]).toMatchObject({ key: "A1", field: "section" });

    const ok = applyTableChange(m, {
      table: "areas",
      set: [{ key: "A1", values: { name: "SLAB1", section: "S200", angle: 45, diaphragm: "D1" } }],
      add: [],
      remove: ["A2"],
    });
    expect(ok.ok).toBe(true);
    if (!ok.ok) return;
    expect(ok.model.areas.length).toBe(1);
    expect(ok.model.areas[0]).toMatchObject({ id: "SLAB1", section: "S200", angle: 45, diaphragm: "D1" });
    // Rename propagated into area loads
    expect(ok.model.load_patterns[0].area_loads[0].area).toBe("SLAB1");
  });

  it("edits, moves, adds, deletes, and rejects unknown area in areaLoads", () => {
    const m = sampleModel();
    expect(areaLoadsTableDef.rows(m)).toEqual([
      { key: "DEAD\x000", values: { pattern: "DEAD", area: "A1", dir: "Z", q: -3 } },
    ]);

    const bad = applyTableChange(m, {
      table: "areaLoads",
      set: [],
      add: [{ pattern: "DEAD", area: "MISSING", dir: "Z", q: -2 }],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.errors[0]).toMatchObject({ key: "add:0", field: "area" });

    const ok = applyTableChange(m, {
      table: "areaLoads",
      set: [{ key: "DEAD\x000", values: { pattern: "LIVE", q: -4.5 } }],
      add: [{ pattern: "DEAD", area: "A2", dir: "Z", q: -1.5 }],
      remove: [],
    });
    expect(ok.ok).toBe(true);
    if (!ok.ok) return;
    expect(ok.model.load_patterns.find((p) => p.id === "DEAD")!.area_loads).toEqual([{ area: "A2", dir: "Z", q: -1.5 }]);
    expect(ok.model.load_patterns.find((p) => p.id === "LIVE")!.area_loads).toEqual([{ area: "A1", dir: "Z", q: -4.5 }]);

    const del = applyTableChange(ok.model, { table: "areaLoads", set: [], add: [], remove: ["LIVE\x000"] });
    expect(del.ok).toBe(true);
    if (del.ok) expect(del.model.load_patterns.find((p) => p.id === "LIVE")!.area_loads).toEqual([]);
  });
});
