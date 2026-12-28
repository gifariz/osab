import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { loadPatternsTableDef } from "./loadPatterns";

function sampleModel() {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    load_patterns: [
      { id: "DEAD", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] },
      { id: "LIVE", type: "live", self_weight: 0, node_loads: [], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
      { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] },
      { id: "BOTH", loads: [{ pattern: "DEAD", scale: 1 }, { pattern: "LIVE", scale: 1 }] },
    ],
  });
}

describe("loadPatterns table (STEP 16)", () => {
  it("edits self-weight, adds a pattern, and swaps two names", () => {
    const m = sampleModel();
    expect(loadPatternsTableDef.rows(m)).toEqual([
      { key: "DEAD", values: { name: "DEAD", type: "dead", selfWeight: 1 } },
      { key: "LIVE", values: { name: "LIVE", type: "live", selfWeight: 0 } },
    ]);

    const res = applyTableChange(m, {
      table: "loadPatterns",
      set: [
        { key: "DEAD", values: { name: "LIVE", selfWeight: 1.1 } },
        { key: "LIVE", values: { name: "DEAD" } },
      ],
      add: [{ name: "WIND", type: "wind", selfWeight: 0 }],
      remove: [],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.load_patterns.map((p) => [p.id, p.type, p.self_weight ?? 0])).toEqual([
      ["LIVE", "dead", 1.1],
      ["DEAD", "live", 0],
      ["WIND", "wind", 0],
    ]);
  });

  it("rejects invalid type and deleting a pattern referenced by another case, and deletes unused patterns", () => {
    const m = sampleModel();
    const bad = applyTableChange(m, {
      table: "loadPatterns",
      set: [{ key: "DEAD", values: { type: "bogus" } }],
      add: [],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.errors[0]).toMatchObject({ key: "DEAD", field: "type" });

    // Deleting DEAD fails because BOTH uses it
    const badDel = applyTableChange(m, {
      table: "loadPatterns",
      set: [],
      add: [],
      remove: ["DEAD"],
    });
    expect(badDel.ok).toBe(false);
    if (!badDel.ok) expect(badDel.errors[0]).toMatchObject({ key: "DEAD", field: "name" });

    // Adding and deleting an unused pattern succeeds
    const m2 = applyTableChange(m, {
      table: "loadPatterns",
      set: [],
      add: [{ name: "TEMP", type: "other", selfWeight: 0 }],
      remove: [],
    });
    expect(m2.ok).toBe(true);
    if (!m2.ok) return;
    const del = applyTableChange(m2.model, {
      table: "loadPatterns",
      set: [],
      add: [],
      remove: ["TEMP"],
    });
    expect(del.ok).toBe(true);
    if (del.ok) expect(del.model.load_patterns.some((p) => p.id === "TEMP")).toBe(false);
  });
});
