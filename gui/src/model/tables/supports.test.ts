import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { restraintsTableDef, springsTableDef } from "./supports";

function sampleModel() {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 5, y: 0, z: 0 },
      { id: "3", x: 0, y: 0, z: 3 },
    ],
    supports: [{ node: "1", fix: "fixed" }],
    springs: [{ node: "2", uz: 1000 }],
  });
}

describe("restraints & springs tables (STEP 15)", () => {
  it("edits, adds, moves (renames), and deletes joint restraints", () => {
    const m = sampleModel();
    expect(restraintsTableDef.rows(m)).toEqual([
      { key: "1", values: { node: "1", ux: true, uy: true, uz: true, rx: true, ry: true, rz: true } },
    ]);

    // Change joint 1 to pinned, add joint 2 as fixed
    const res1 = applyTableChange(m, {
      table: "restraints",
      set: [{ key: "1", values: { rx: false, ry: false, rz: false } }],
      add: [{ node: "2", ux: true, uy: true, uz: true, rx: true, ry: true, rz: true }],
      remove: [],
    });
    expect(res1.ok).toBe(true);
    if (!res1.ok) return;
    expect(res1.model.supports.find((s) => s.node === "1")?.fix).toBe("pinned");
    expect(res1.model.supports.find((s) => s.node === "2")?.fix).toBe("fixed");

    // Move support from joint 2 to joint 3, and delete joint 1
    const res2 = applyTableChange(res1.model, {
      table: "restraints",
      set: [{ key: "2", values: { node: "3" } }],
      add: [],
      remove: ["1"],
    });
    expect(res2.ok).toBe(true);
    if (!res2.ok) return;
    expect(res2.model.supports.map((s) => s.node)).toEqual(["3"]);
  });

  it("rejects unknown or duplicate joints in restraints without mutating the model", () => {
    const m = sampleModel();
    const bad = applyTableChange(m, {
      table: "restraints",
      set: [],
      add: [
        { node: "99", ux: true },
        { node: "1", ux: true },
      ],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) {
      expect(bad.errors.length).toBe(2);
      expect(bad.errors[0]).toMatchObject({ key: "add:0", field: "node" });
      expect(bad.errors[1]).toMatchObject({ key: "add:1", field: "node" });
    }
  });

  it("edits, adds, moves (renames), deletes, and rejects negative stiffness in joint springs", () => {
    const m = sampleModel();
    expect(springsTableDef.rows(m)[0]).toMatchObject({ key: "2", values: { node: "2", uz: 1000 } });
    const bad = applyTableChange(m, {
      table: "springs",
      set: [{ key: "2", values: { uz: -50 } }],
      add: [],
      remove: [],
    });
    expect(bad.ok).toBe(false);
    if (!bad.ok) {
      expect(bad.errors[0]).toMatchObject({ key: "2", field: "uz" });
    }

    const ok = applyTableChange(m, {
      table: "springs",
      set: [{ key: "2", values: { node: "3", uz: 2500, rx: 100 } }],
      add: [{ node: "1", ux: 500 }],
      remove: [],
    });
    expect(ok.ok).toBe(true);
    if (!ok.ok) return;
    expect(ok.model.springs.find((s) => s.node === "2")).toBeUndefined();
    expect(ok.model.springs.find((s) => s.node === "3")).toMatchObject({ node: "3", uz: 2500, rx: 100 });
    expect(ok.model.springs.find((s) => s.node === "1")).toMatchObject({ node: "1", ux: 500 });

    const del = applyTableChange(ok.model, {
      table: "springs",
      set: [],
      add: [],
      remove: ["1", "3"],
    });
    expect(del.ok).toBe(true);
    if (del.ok) expect(del.model.springs).toEqual([]);
  });
});
