import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { diffTable } from "./diff";
import { materialsTableDef } from "./materials";
import type { Model } from "../types";

function sampleModel(): Model {
  const m = normalizeModel({});
  m.materials = [
    { id: "S355", type: "steel", E: 210e6, nu: 0.3, weight: 77, fy: 355e3, fu: 510e3 },
    { id: "C30", type: "concrete", E: 33e6, nu: 0.2, weight: 25, fc: 30e3 },
  ];
  m.frames = [
    { id: "F1", type: "frame", nodes: ["1", "2"], section: "SEC1", material: "S355" },
  ];
  return m;
}

describe("materials table apply & command", () => {
  it("edits, renames, adds, and deletes materials in one pass", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "materials",
      set: [{ key: "S355", values: { name: "A992", E: 200e6, fy: 345e3 } }],
      add: [{ name: "C40", type: "concrete", E: 35e6, nu: 0.2, fc: 40e3 }],
      remove: ["C30"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.materials.map((x) => x.id)).toEqual(["A992", "C40"]);
    expect(res.model.materials[0].E).toBe(200e6);
    expect(res.model.materials[0].fy).toBe(345e3);
    expect(res.model.frames[0].material).toBe("A992");
    // Original model is untouched
    expect(m.materials.map((x) => x.id)).toEqual(["S355", "C30"]);
    expect(m.frames[0].material).toBe("S355");
  });

  it("collects all errors across rows and applies nothing when any row is invalid", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "materials",
      set: [{ key: "S355", values: { E: -5 } }],
      add: [{ name: "BAD", type: "steel", E: 200e6, nu: 0.6 }],
      remove: ["S355"], // used by F1
    });
    expect(res.ok).toBe(false);
    if (res.ok) return;
    expect(res.errors.length).toBe(3);
    expect(res.errors.map((e) => [e.key, e.field])).toEqual([
      ["S355", "E"],
      ["add:0", "G"],
      ["S355", "name"],
    ]);
  });

  it("swaps two material names cleanly", () => {
    const m = sampleModel();
    const rows = materialsTableDef.rows(m);
    const ch = diffTable(materialsTableDef, rows, [
      { key: "S355", values: { ...rows[0].values, name: "C30" } },
      { key: "C30", values: { ...rows[1].values, name: "S355" } },
    ]);
    const res = applyTableChange(m, ch);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.materials.find((x) => x.id === "C30")?.E).toBe(210e6);
    expect(res.model.materials.find((x) => x.id === "S355")?.E).toBe(33e6);
    expect(res.model.frames[0].material).toBe("C30");
  });
});
