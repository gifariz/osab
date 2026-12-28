import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { diffTable } from "./diff";
import { framesTableDef } from "./frames";
import type { Model } from "../types";

function sampleModel(): Model {
  const m = normalizeModel({});
  m.nodes = [
    { id: "1", x: 0, y: 0, z: 0, special: true },
    { id: "2", x: 5, y: 0, z: 0, special: true },
    { id: "3", x: 5, y: 0, z: 3, special: true },
  ];
  m.materials = [
    { id: "S1", type: "steel", E: 200e6, nu: 0.3 },
    { id: "S2", type: "steel", E: 210e6, nu: 0.3 },
  ];
  m.sections = [
    { id: "B1", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6 },
    { id: "C1", A: 0.02, I33: 2e-4, I22: 4e-5, J: 2e-6 },
  ];
  m.frames = [
    { id: "M1", type: "frame", nodes: ["1", "2"], section: "B1", material: "S1" },
    { id: "M2", type: "frame", nodes: ["2", "3"], section: "C1", material: "S1", angle: 90 },
  ];
  m.groups = [{ id: "G1", nodes: [], frames: ["M1"], links: [], areas: [] }];
  return m;
}

describe("frames table", () => {
  it("edits section, material, angle, renames, adds, and deletes frames", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "frames",
      set: [{ key: "M1", values: { name: "B_MAIN", section: "C1", material: "S2", angle: 45 } }],
      add: [{ name: "D1", i: "1", j: "3", section: "B1", material: "S1", angle: 15 }],
      remove: ["M2"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.frames.map((e) => e.id)).toEqual(["B_MAIN", "D1"]);
    expect(res.model.frames[0].section).toBe("C1");
    expect(res.model.frames[0].material).toBe("S2");
    expect(res.model.frames[0].angle).toBe(45);
    expect(res.model.frames[1].nodes).toEqual(["1", "3"]);
    expect(res.model.groups?.[0].frames).toEqual(["B_MAIN"]);
  });

  it("swaps two frame names cleanly", () => {
    const m = sampleModel();
    const rows = framesTableDef.rows(m);
    const ch = diffTable(framesTableDef, rows, [
      { key: "M1", values: { ...rows[0].values, name: "M2" } },
      { key: "M2", values: { ...rows[1].values, name: "M1" } },
    ]);
    const res = applyTableChange(m, ch);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.frames.find((e) => e.id === "M2")?.section).toBe("B1");
    expect(res.model.frames.find((e) => e.id === "M1")?.section).toBe("C1");
  });

  it("refuses a frame moved onto another frame's joints, as drawing does, judged after all rows changed", () => {
    const m = sampleModel();
    const nodes = (id: string, i: string, j: string) => ({ key: id, values: { i, j } });
    const change = (set: { key: string; values: Record<string, string> }[], remove: string[] = []) => applyTableChange(m, { table: "frames", set, add: [], remove });
    // M1 onto M2's joints, either way round: the message of drawing, at that row.
    for (const set of [[nodes("M1", "2", "3")], [nodes("M1", "3", "2")]]) {
      const res = change(set);
      expect(res).toMatchObject({ ok: false, errors: [{ key: "M1", field: "i", message: "err.memberExists" }] });
    }
    // Two frames that trade places, a frame turned round, and a frame moved where a deleted one was are fine.
    expect(change([nodes("M1", "2", "3"), nodes("M2", "1", "2")]).ok).toBe(true);
    expect(change([nodes("M1", "2", "1")]).ok).toBe(true);
    expect(change([nodes("M1", "2", "3")], ["M2"]).ok).toBe(true);
    // Frames that shared their joints before the edit do not stop another edit of them.
    m.frames.push({ ...m.frames[0], id: "M9" });
    expect(change([{ key: "M9", values: { section: "C1" } }]).ok).toBe(true);
  });

  it("rejects unknown joints, sections, materials, and same-joint frames", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "frames",
      set: [{ key: "M1", values: { i: "1", j: "1", section: "NOPE", material: "NOPE" } }],
      add: [{ name: "M3", i: "99", j: "2", section: "B1", material: "S1" }],
      remove: [],
    });
    expect(res.ok).toBe(false);
    if (res.ok) return;
    expect(res.errors.length).toBeGreaterThanOrEqual(3);
  });
});
