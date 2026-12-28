// The tables of the results step 2 stored for nonlinear cases (docs/RESULTS_FORMAT.md, `link_deformations`,
// `soil_pressures`): Link Deformations for links with a law and Soil Pressure under one-sided area springs, each
// listed only when the model has such links or areas, with the case first like the other result tables.

import { describe, expect, it } from "vitest";

import { KIND_FIELDS } from "../../contract/resultCases";
import { normalizeModel } from "../../model/ops";
import type { CaseResult, Results } from "../../model/types";
import { modelUnits } from "../../units/display";
import { CASE_TABLES, TABLE_KINDS, TABLE_TREE, buildTable, hasTable } from "./tableData";

const model = (law: boolean, oneSided: boolean) =>
  normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [{ id: "1" }, { id: "2", x: 3 }, { id: "3", x: 3, y: 3 }, { id: "4", y: 3 }, { id: "5", z: -1 }],
    materials: [{ id: "C", E: 30e6, nu: 0.2 }],
    area_sections: [{ id: "MAT", type: "shell-thick", material: "C", thickness: 0.5 }],
    areas: [{ id: "A", nodes: ["1", "2", "3", "4"], section: "MAT", area_spring: "SOIL" }],
    area_spring_props: [{ id: "SOIL", u3: 20000, ...(oneSided ? { one_sided: { u3: "compression" } } : {}) }],
    links: [{ id: "K1", type: "linear", nodes: ["5", "1"], property: "GAP" }],
    link_properties: [{ id: "GAP", stiffness: { U1: 4000 }, ...(law ? { nonlinear: { U1: { law: "gap", stiffness: 9000, opening: 0.01 } } } : {}) }],
  });

const c = {
  id: "NL",
  displacements: [],
  reactions: [],
  frames: [],
  links: [],
  link_deformations: [{ element: "K1", u: [-0.012, 0.001, 0, 0, 0, 0.002] }],
  soil_pressures: [
    { element: "A", node: "1", pressure: -35.5 },
    { element: "A", node: "2", pressure: 0 },
  ],
} as unknown as CaseResult;
const results = { title: "", units: { force: "kN", length: "m" }, notes: [], cases: [c] } as unknown as Results;

describe("link deformation and soil pressure tables", () => {
  it("are listed with the element tables, per case, from the primary results, only for links with a law and one-sided area springs", () => {
    expect(TABLE_TREE.some((g) => g.items.some((x) => typeof x !== "string" && x.items.includes("linkDeformations") && x.items.includes("soilPressures")))).toBe(true);
    expect(CASE_TABLES).toEqual(expect.arrayContaining(["linkDeformations", "soilPressures"]));
    expect(TABLE_KINDS.linkDeformations).toBe("primary");
    expect(TABLE_KINDS.soilPressures).toBe("primary");
    expect(KIND_FIELDS.primary).toEqual(expect.arrayContaining(["link_deformations", "soil_pressures"]));
    expect(hasTable("linkDeformations", model(true, true), results)).toBe(true);
    expect(hasTable("soilPressures", model(true, true), results)).toBe(true);
    expect(hasTable("linkDeformations", model(false, true), results)).toBe(false);
    expect(hasTable("soilPressures", model(true, false), results)).toBe(false);
    expect(hasTable("linkDeformations", model(true, true), null)).toBe(false);
  });

  it("give each link's six deformations and each corner's pressure, the case first", () => {
    const m = model(true, true);
    const ctx = { model: m, results, cases: [c], heads: [c], patterns: null, U: modelUnits(m) };
    const d = buildTable("linkDeformations", ctx);
    expect(d.head.map((h) => h.split(" ")[0])).toEqual(["Case", "Link", "U1", "U2", "U3", "R1", "R2", "R3"]);
    expect(d.qs).toEqual([null, null, "displacement", "displacement", "displacement", "rotation", "rotation", "rotation"]);
    expect(d.rows).toEqual([["NL", "K1", -0.012, 0.001, 0, 0, 0, 0.002]]);
    const p = buildTable("soilPressures", ctx);
    expect(p.head.slice(0, 3)).toEqual(["Case", "Element", "Joint"]);
    expect(p.qs).toEqual([null, null, null, "forcePerArea"]);
    expect(p.rows).toEqual([
      ["NL", "A", "1", -35.5],
      ["NL", "A", "2", 0],
    ]);
  });
});
