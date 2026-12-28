import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { diffTable } from "./diff";
import { jointsTableDef } from "./joints";
import type { Model } from "../types";

function sampleModel(): Model {
  const m = normalizeModel({});
  m.diaphragms = [{ id: "D1" }];
  m.nodes = [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 5, y: 0, z: 0, diaphragm: "D1" },
    { id: "3", x: 5, y: 0, z: 3, special: true },
  ];
  m.materials = [{ id: "S", type: "steel", E: 200e6, nu: 0.3 }];
  m.sections = [{ id: "B1", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6 }];
  m.frames = [{ id: "M1", type: "frame", nodes: ["1", "2"], section: "B1", material: "S" }];
  m.groups = [{ id: "G1", nodes: ["1", "2"], frames: ["M1"], links: [], areas: [] }];
  m.monitors = [{ id: "MON1", joint: "2", dof: "UX" }];
  return m;
}

describe("joints table", () => {
  it("moves coordinates, changes diaphragm, renames (updating frames, groups, monitors), adds, and deletes", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "joints",
      set: [
        { key: "1", values: { name: "J1", x: 1, diaphragm: "D1" } },
        { key: "2", values: { name: "J2", diaphragm: "" } },
      ],
      add: [{ name: "J4", x: 10, y: 0, z: 0, diaphragm: "D1" }],
      remove: ["3"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.nodes.map((n) => n.id)).toEqual(["J1", "J2", "J4"]);
    expect(res.model.nodes[0].x).toBe(1);
    expect(res.model.nodes[0].diaphragm).toBe("D1");
    expect(res.model.nodes[1].diaphragm).toBeUndefined();
    expect(res.model.frames[0].nodes).toEqual(["J1", "J2"]);
    expect(res.model.groups?.[0].nodes).toEqual(["J1", "J2"]);
    expect(res.model.monitors?.[0].joint).toBe("J2");
  });

  it("swaps two joint names cleanly", () => {
    const m = sampleModel();
    const rows = jointsTableDef.rows(m);
    const ch = diffTable(jointsTableDef, rows, [
      { key: "1", values: { ...rows[0].values, name: "2" } },
      { key: "2", values: { ...rows[1].values, name: "1" } },
      { key: "3", values: { ...rows[2].values } },
    ]);
    const res = applyTableChange(m, ch);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.nodes.find((n) => n.id === "2")?.x).toBe(0);
    expect(res.model.nodes.find((n) => n.id === "1")?.x).toBe(5);
    expect(res.model.frames[0].nodes).toEqual(["2", "1"]);
    expect(res.model.monitors?.[0].joint).toBe("1");
  });

  it("rejects colliding coordinates, unknown diaphragms, and duplicate names", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "joints",
      set: [
        { key: "1", values: { x: 5, y: 0, z: 0 } }, // collides with 2
        { key: "2", values: { diaphragm: "NOPE" } },
      ],
      add: [{ name: "1", x: 20, y: 0, z: 0 }], // duplicate id
      remove: [],
    });
    expect(res.ok).toBe(false);
    if (res.ok) return;
    expect(res.errors.length).toBeGreaterThanOrEqual(2);
  });
});
