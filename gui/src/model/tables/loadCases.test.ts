import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { loadCasesTableDef } from "./loadCases";

function sampleModel() {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    load_patterns: [
      { id: "DEAD", type: "dead", node_loads: [], frame_loads: [], area_loads: [] },
      { id: "LIVE", type: "live", node_loads: [], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
      { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] },
      { id: "NL_PUSH", loads: [{ pattern: "LIVE", scale: 1 }], nonlinear: { geometry: "p-delta" } },
    ],
  });
}

describe("loadCases table (STEP 19)", () => {
  it("marks non-linear-static cases read-only and refuses editing or deleting them", () => {
    const m = sampleModel();
    const rows = loadCasesTableDef.rows(m);
    expect(loadCasesTableDef.rowReadOnly!(rows[0], m)).toBe(false);
    expect(loadCasesTableDef.rowReadOnly!(rows[2], m)).toBe(true);

    const bad = applyTableChange(m, {
      table: "loadCases",
      set: [{ key: "NL_PUSH\x000", values: { scale: 2 } }],
      add: [],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.errors[0]).toMatchObject({ key: "NL_PUSH\x000" });
  });

  it("edits factors, adds rows/cases, renames a linear static case, and deletes one", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "loadCases",
      set: [{ key: "DEAD\x000", values: { case: "DL_CASE", scale: 1.2 } }],
      add: [
        { case: "DL_CASE", pattern: "LIVE", scale: 0.5 },
        { case: "COMBO_STATIC", pattern: "DEAD", scale: 1.0 },
      ],
      remove: ["LIVE\x000"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.load_cases.find((c) => c.id === "LIVE")).toBeUndefined();
    expect(res.model.load_cases.find((c) => c.id === "DL_CASE")?.loads).toEqual([
      { pattern: "DEAD", scale: 1.2 },
      { pattern: "LIVE", scale: 0.5 },
    ]);
    expect(res.model.load_cases.find((c) => c.id === "COMBO_STATIC")?.loads).toEqual([
      { pattern: "DEAD", scale: 1.0 },
    ]);
    // Read-only nonlinear case stays untouched
    expect(res.model.load_cases.find((c) => c.id === "NL_PUSH")?.nonlinear).toEqual({ geometry: "p-delta" });
  });
});
