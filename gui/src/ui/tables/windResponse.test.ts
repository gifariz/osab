// Display > Tables > Wind Response: a KDS 41 12 00 wind pattern's response per story (patterns with "response"),
// part of each case's summary as the automatic lateral loads are.

import { describe, expect, it } from "vitest";

import { headOf, pendingCase } from "../../ipc/resultCases";
import { normalizeModel } from "../../model/ops";
import type { CaseResult, Results } from "../../model/types";
import { modelUnits } from "../../units/display";
import { buildTable, hasTable } from "./tableData";

const rows = [
  { pattern: "W", story: "Story2", along_disp: 0.012, along_accel: 0.05, across_disp: 0.02, across_accel: 0.08, rotation: 0.0004, rotation_accel: 0.002 },
  { pattern: "W", story: "Story1", along_disp: 0.004, along_accel: 0.02 },
];
const windCase = { id: "W", displacements: [{ node: "1", ux: 0.01, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }], reactions: [], frames: [], links: [], wind_response: rows } as unknown as CaseResult;
const dead = { id: "DEAD", displacements: [], reactions: [], frames: [], links: [] } as unknown as CaseResult;

describe("the wind response table", () => {
  const m = normalizeModel({ units: { force: "kN", length: "m" }, nodes: [{ id: "1", x: 0, y: 0, z: 0 }] });
  const U = modelUnits(m);

  it("comes with the case's summary, so it shows before the case's values are loaded", () => {
    expect(headOf(windCase).wind_response).toEqual(rows);
    expect(headOf(dead)).not.toHaveProperty("wind_response");
    expect(pendingCase(headOf(windCase)).wind_response).toEqual(rows);
  });

  it("lists each story's along-wind, across-wind and torsional values; blank where a building has none", () => {
    const heads = [pendingCase(headOf(windCase)), pendingCase(headOf(dead))];
    const results = { cases: heads } as unknown as Results;
    expect(hasTable("windResponse", m, results)).toBe(true);
    expect(hasTable("windResponse", m, { cases: [pendingCase(headOf(dead))] } as unknown as Results)).toBe(false);
    const table = buildTable("windResponse", { model: m, results, cases: [], heads, patterns: null, U });
    expect(table.head).toEqual([
      "Case", "Pattern", "Story", `Along-wind displacement (${U.label("displacement")})`, `Along-wind acceleration (${U.label("acceleration")})`,
      `Across-wind displacement (${U.label("displacement")})`, `Across-wind acceleration (${U.label("acceleration")})`, `Torsional rotation (${U.label("rotation")})`,
      "Angular acceleration (rad/s²)",
    ]);
    expect(table.rows).toEqual([
      ["W", "W", "Story2", 0.012, 0.05, 0.02, 0.08, 0.0004, 0.002],
      ["W", "W", "Story1", 0.004, 0.02, "", "", "", ""],
    ]);
  });
});
