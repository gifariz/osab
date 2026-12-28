import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange } from "./apply";
import { areaSectionsTableDef } from "./areaSections";
import type { Model } from "../types";

function sampleModel(): Model {
  const m = normalizeModel({});
  m.materials = [
    { id: "C30", type: "concrete", E: 33e6, nu: 0.2 },
    { id: "S355", type: "steel", E: 210e6, nu: 0.3 },
  ];
  m.area_sections = [
    { id: "SLAB1", property_type: "slab", type: "shell-thin", material: "C30", thickness: 0.2 },
    { id: "WALL1", property_type: "wall", type: "shell-thick", material: "C30", thickness: 0.3 },
    {
      id: "DECK1",
      property_type: "deck",
      type: "membrane",
      material: "C30",
      thickness: 0.13,
      one_way: true,
      deck: {
        type: "filled",
        steel: "S355",
        slab_depth: 0.08,
        rib_depth: 0.05,
        rib_width_top: 0.12,
        rib_width_bottom: 0.08,
        rib_spacing: 0.3,
        shear_thickness: 0.001,
        unit_weight: 0.1,
      },
    },
  ];
  m.areas = [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "SLAB1" }];
  return m;
}

describe("areaSections table", () => {
  it("edits, renames, adds, and deletes slab/wall sections", () => {
    const m = sampleModel();
    const res = applyTableChange(m, {
      table: "areaSections",
      set: [{ key: "SLAB1", values: { name: "SLAB_200", thickness: 0.25, type: "shell-thick" } }],
      add: [{ name: "WALL2", property_type: "wall", type: "shell-thin", material: "C30", thickness: 0.35 }],
      remove: ["WALL1"],
    });
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.area_sections.map((s) => s.id)).toEqual(["SLAB_200", "DECK1", "WALL2"]);
    expect(res.model.areas[0].section).toBe("SLAB_200");
  });

  it("keeps decks read-only and rejects invalid material or thickness", () => {
    const m = sampleModel();
    const rows = areaSectionsTableDef.rows(m);
    expect(areaSectionsTableDef.rowReadOnly?.(rows[2], m)).toBe(true);
    expect(areaSectionsTableDef.rowReadOnly?.(rows[0], m)).toBe(false);

    const res = applyTableChange(m, {
      table: "areaSections",
      set: [
        { key: "DECK1", values: { thickness: 0.15 } },
        { key: "SLAB1", values: { material: "MISSING", thickness: -0.1 } },
      ],
      add: [],
      remove: ["DECK1", "SLAB1"],
    });
    expect(res.ok).toBe(false);
    if (res.ok) return;
    expect(res.errors.length).toBeGreaterThanOrEqual(4);
  });
});
