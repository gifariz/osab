import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { frameSectionsTableDef } from "./frameSections";
import type { Model } from "../types";

function sampleModel(): Model {
  const m = normalizeModel({});
  m.materials = [{ id: "S", type: "steel", E: 200e6, nu: 0.3 }];
  m.sections = [
    { id: "GEN1", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6, As2: 0.005, depth: 0.4, width: 0.2 },
    { id: "GEN2", A: 0.02, I33: 2e-4, I22: 4e-5, J: 2e-6 },
    {
      id: "RECT1",
      A: 0.12,
      I33: 1.6e-3,
      I22: 9e-4,
      J: 1e-3,
      shape: { type: "rectangle", depth: 0.4, width: 0.3 },
    },
    {
      id: "NP1",
      A: 0,
      I33: 0,
      I22: 0,
      J: 0,
      nonprismatic: { segments: [{ start: "GEN1", end: "GEN2", var_length: 1 }] },
    },
  ];
  m.frames = [{ id: "F1", type: "frame", nodes: ["1", "2"], section: "RECT1", material: "S" }];
  return m;
}

describe("frameSections table", () => {
  it("edits General section numbers and marks shaped/nonprismatic numbers read-only", () => {
    const m = sampleModel();
    const rows = frameSectionsTableDef.rows(m);
    const colA = frameSectionsTableDef.columns.find((c) => c.field === "A")!;
    expect(typeof colA.readOnly === "function" && colA.readOnly(rows[0], m)).toBe(false);
    expect(typeof colA.readOnly === "function" && colA.readOnly(rows[2], m)).toBe(true);
    expect(typeof colA.readOnly === "function" && colA.readOnly(rows[3], m)).toBe(true);

    const ok = applyTableChange(m, {
      table: "frameSections",
      set: [{ key: "GEN1", values: { A: 0.015, depth: 0.5 } }],
      add: [{ name: "GEN3", A: 0.03, I33: 3e-4, I22: 5e-5, J: 3e-6 }],
      remove: [],
    });
    expect(ok.ok).toBe(true);
    if (!ok.ok) return;
    expect(ok.model.sections.find((s) => s.id === "GEN1")?.A).toBe(0.015);
    expect(ok.model.sections.find((s) => s.id === "GEN3")?.I33).toBe(3e-4);
  });

  it("refuses editing read-only numbers on shaped sections and invalid values", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "frameSections",
      set: [
        { key: "RECT1", values: { A: 0.5 } },
        { key: "GEN2", values: { I33: -1 } },
        { key: "GEN1", values: { I23: 1e-6 } }, // referred by NP1
      ],
      add: [],
      remove: [],
    });
    expect(res.ok).toBe(false);
    if (res.ok) return;
    expect(res.errors.map((e) => [e.key, e.field])).toEqual([
      ["RECT1", "A"],
      ["GEN2", "I33"],
      ["GEN1", "I23"],
    ]);
  });

  it("renames sections across frames and nonprismatic segments, and blocks deleting used sections", () => {
    const m = sampleModel();
    const renamed = applyTableChange(m, {
      table: "frameSections",
      set: [
        { key: "RECT1", values: { name: "RECT_NEW" } },
        { key: "GEN1", values: { name: "GEN1_NEW" } },
      ],
      add: [],
      remove: [],
    });
    expect(renamed.ok).toBe(true);
    if (!renamed.ok) return;
    expect(renamed.model.frames[0].section).toBe("RECT_NEW");
    expect(renamed.model.sections.find((s) => s.id === "NP1")?.nonprismatic?.segments[0].start).toBe("GEN1_NEW");

    const delBad = applyTableChange(m, {
      table: "frameSections",
      set: [],
      add: [],
      remove: ["RECT1", "GEN1"],
    });
    expect(delBad.ok).toBe(false);
    if (delBad.ok) return;
    expect(delBad.errors.length).toBe(2);

    const delOk = applyTableChange(m, {
      table: "frameSections",
      set: [],
      add: [],
      remove: ["NP1"],
    });
    expect(delOk.ok).toBe(true);
    if (!delOk.ok) return;
    expect(delOk.model.sections.some((s) => s.id === "NP1")).toBe(false);
  });
});
