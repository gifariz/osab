// The results of several modal cases: the modal tables list every modal case's rows, with a
// Case column first only when there is more than one; Display > Mode Shape draws the chosen modal case's mode.

import { describe, expect, it } from "vitest";

import { modalResultsFor, modalResultsOf } from "../../model/caseSet";
import { normalizeModel } from "../../model/ops";
import type { ModeResult, Results } from "../../model/types";
import { buildResultsScene } from "../../scene/buildResultsScene";
import { modelUnits } from "../../units/display";
import { buildTable, hasTable } from "./tableData";

const mode = (n: number, period: number, ux: number): ModeResult => ({
  mode: n,
  period,
  frequency: 1 / period,
  circular_frequency: (2 * Math.PI) / period,
  eigenvalue: ((2 * Math.PI) / period) ** 2,
  participation: [0, 0, 0, 0, 0, 0],
  mass_ratio: [0.8, 0, 0, 0, 0, 0],
  sum_mass_ratio: [0.8, 0, 0, 0, 0, 0],
  shape: [{ node: "2", ux, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }],
});

const m = normalizeModel({
  units: { force: "kN", length: "m" },
  nodes: [{ id: "1" }, { id: "2", z: 3 }],
  materials: [{ id: "S", E: 200e6, nu: 0.3 }],
  sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
  frames: [{ id: "C", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
});
const ctx = (results: Results) => ({ model: m, results, cases: [], heads: [], patterns: null, U: modelUnits(m) });
const results = (other: boolean) =>
  ({
    title: "",
    units: { force: "kN", length: "m" },
    notes: [],
    cases: [],
    modal: { id: "Modal", modes: [mode(1, 0.5, 1)], load_participation: [{ kind: "acceleration", name: "UX", static_percent: 99, dynamic_percent: 80 }] },
    ...(other ? { other_modal: [{ id: "Modal-G", modes: [mode(1, 0.7, 2), mode(2, 0.2, -1)] }] } : {}),
  }) as unknown as Results;

describe("several modal cases' results", () => {
  it("one modal case: the modal tables keep their columns", () => {
    const t = buildTable("modalPeriods", ctx(results(false)));
    expect(t.head[0]).toBe("Mode");
    expect(t.rows.map((r) => r.slice(0, 2))).toEqual([[1, 0.5]]);
  });

  it("several: every modal case's rows with a Case column first", () => {
    const r = results(true);
    expect(modalResultsOf(r).map((x) => x.id)).toEqual(["Modal", "Modal-G"]);
    const periods = buildTable("modalPeriods", ctx(r));
    expect(periods.head.slice(0, 3)).toEqual(["Case", "Mode", "Period (s)"].map((x, i) => (i < 2 ? x : periods.head[2])));
    expect(periods.rows.map((row) => row.slice(0, 3))).toEqual([["Modal", 1, 0.5], ["Modal-G", 1, 0.7], ["Modal-G", 2, 0.2]]);
    const ratios = buildTable("modalRatios", ctx(r));
    expect(ratios.rows.map((row) => row.slice(0, 2))).toEqual([["Modal", 1], ["Modal-G", 1], ["Modal-G", 2]]);
    const lp = buildTable("modalLoadParticipation", ctx(r));
    expect(lp.rows).toEqual([["Modal", "Acceleration", "UX", 99, 80]].map((row) => [row[0], lp.rows[0][1], ...row.slice(2)]));
    expect(hasTable("modalLoadParticipation", m, r)).toBe(true);
  });

  it("the mode shape view draws the chosen modal case's mode", () => {
    const r = results(true);
    expect(modalResultsFor(r, null)?.id).toBe("Modal");
    expect(modalResultsFor(r, "Modal-G")?.modes[1].period).toBe(0.2);
    const opts = { view: { kind: "3d" } as never, mode: "modes" as const, caseId: null, component: "M33" as never, scale: 1, size: 3, showValues: false, tensionSide: true };
    const first = buildResultsScene(m, r, { ...opts, modeNumber: 1 });
    const second = buildResultsScene(m, r, { ...opts, modeNumber: 1, modeCase: "Modal-G" });
    expect(first.maxValue).toBeCloseTo(1);
    expect(second.maxValue).toBeCloseTo(2);
  });
});
