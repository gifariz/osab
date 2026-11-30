import { describe, expect, it } from "vitest";
import { normalizeModel } from "../../model/ops";
import { modelUnits } from "../../units/display";
import { buildTable, hasTable, TABLE_TREE } from "./tableData";

const m = normalizeModel({
  units: { force: "kN", length: "m" },
  nodes: [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 0.5, y: 0, z: 0 },
    { id: "3", x: 1, y: 0, z: 0 },
  ],
  links: [
    { id: "K1", type: "linear", nodes: ["2", "1"], property: "EJ", angle: 15 },
    { id: "K2", type: "rigid", nodes: ["2", "3"] },
  ],
  link_properties: [
    { id: "EJ", fixed: ["U2"], dj2: 0.25 },
    { id: "SP", fixed: ["U1"], stiffness: { U3: 2000, R1: 50 } },
  ],
});
const ctx = { model: m, results: null, cases: [], heads: [], patterns: null, U: modelUnits(m) };

describe("link tables", () => {
  it("Links lists each link's property and angle (a rigid link is Rigid, with no angle)", () => {
    const t = buildTable("links", ctx);
    expect(t.head).toEqual(["Link", "Type", "Joint i", "Joint j", "Property", "Angle"]);
    expect(t.rows).toEqual([
      ["K1", "linear", "2", "1", "EJ", 15],
      ["K2", "rigid", "2", "3", "Rigid", ""],
    ]);
  });

  it("Link Properties gives each direction Fixed, Free or its spring's stiffness, and dj2, dj3", () => {
    expect(hasTable("linkProps", m, null)).toBe(true);
    expect(hasTable("linkProps", normalizeModel({ units: { force: "kN", length: "m" }, nodes: [] }), null)).toBe(false);
    expect(TABLE_TREE[0].items.some((g) => typeof g !== "string" && g.items.includes("linkProps"))).toBe(true);
    const t = buildTable("linkProps", ctx);
    expect(t.head[0]).toBe("Property");
    expect(t.head.slice(1, 7).map((h) => h.split(" ")[0])).toEqual(["U1", "U2", "U3", "R1", "R2", "R3"]);
    expect(t.qs).toEqual([null, "transStiffness", "transStiffness", "transStiffness", "rotStiffness", "rotStiffness", "rotStiffness", "distance", "distance"]);
    expect(t.rows).toEqual([
      ["EJ", "Free", "Fixed", "Free", "Free", "Free", "Free", 0.25, 0],
      ["SP", "Fixed", "Free", 2000, 50, "Free", "Free", 0, 0],
    ]);
  });
});
