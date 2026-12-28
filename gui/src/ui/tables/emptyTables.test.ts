// Tables without rows that take a first row in the Tables window: restraints, springs, joint loads, frame loads.

import { describe, expect, it } from "vitest";

import { applyTableChange } from "../../model/tables/apply";
import { getTableDef } from "../../model/tables/registry";
import type { RowValues } from "../../model/tables/types";
import { normalizeModel } from "../../model/io/normalize";
import type { Model } from "../../model/types";
import { hasTable, type TableId } from "./tableData";

function bareModel(): Model {
  return normalizeModel({
    materials: [{ id: "S", E: 200e6, nu: 0.3 }],
    sections: [{ id: "B", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6 }],
    nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 5, y: 0, z: 0 }],
    frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], section: "B", material: "S" }],
    load_patterns: [{ id: "DEAD" }],
  });
}

const FIRST: [TableId, RowValues, (m: Model) => unknown][] = [
  ["restraints", { node: "1", ux: true, uy: true, uz: true }, (m) => m.supports.map((s) => s.node)],
  ["springs", { node: "2", uz: 500 }, (m) => m.springs.map((s) => s.node)],
  ["jointLoads", { pattern: "DEAD", node: "2", fz: -10 }, (m) => m.load_patterns[0].node_loads.map((l) => l.node)],
  ["frameLoads", { pattern: "DEAD", frame: "F1", type: "uniform", dir: "Z", w: -3 }, (m) => m.load_patterns[0].frame_loads.map((l) => l.frame)],
];

describe("tables without rows", () => {
  it.each(FIRST)("%s is listed, and takes a first row", (id, row, at) => {
    const m = bareModel();
    expect(getTableDef(id)!.rows(m)).toEqual([]);
    expect(hasTable(id, m, null)).toBe(true);
    const res = applyTableChange(m, { table: id, set: [], add: [row], remove: [] });
    expect(res.ok ? at(res.model) : res.errors).toEqual([row.frame ?? row.node]);
  });

  it("are not listed without anything a row could be given to", () => {
    const none = normalizeModel({ load_patterns: [{ id: "DEAD" }] });
    for (const [id] of FIRST) expect(hasTable(id, none, null)).toBe(false);
    const m = { ...bareModel(), load_patterns: [] };
    expect(hasTable("jointLoads", m, null) || hasTable("frameLoads", m, null)).toBe(false);
  });
});
