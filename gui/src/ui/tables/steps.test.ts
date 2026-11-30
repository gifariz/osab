import { describe, expect, it } from "vitest";
import type { CaseResult } from "../../model/types";
import { normalizeModel } from "../../model/ops";
import { modelUnits } from "../../units/display";
import { resultKey, resultLabel } from "../../scene/buildResultsScene";
import { buildTable } from "./tableData";

/** A result with one joint's displacement (the rest empty). */
const result = (id: string, step: CaseResult["step"], uz: number): CaseResult =>
  ({ id, ...(step !== undefined ? { step } : {}), displacements: [{ node: "1", ux: 0, uy: 0, uz, rx: 0, ry: 0, rz: 0 }], reactions: [], frames: [], links: [] }) as unknown as CaseResult;

describe("multi-step results", () => {
  const m = normalizeModel({ units: { force: "kN", length: "m" }, nodes: [{ id: "1", x: 0, y: 0, z: 0 }] });
  const ctx = (cases: CaseResult[]) => ({ model: m, results: null, cases, heads: cases, patterns: null, U: modelUnits(m) });

  it("labels and keys a numbered step apart from Max and Min", () => {
    const s2 = result("EQX", 2, -1);
    expect(resultLabel(s2)).toBe("EQX (step 2)");
    expect(resultKey(s2)).toBe("EQX|2");
    expect(resultLabel(result("ULS", "max", 0))).toBe("ULS (Max)");
    expect(resultLabel(result("DEAD", undefined, 0))).toBe("DEAD");
  });

  it("tables get a Step column when a chosen result has a step, and keep their columns otherwise", () => {
    const plain = buildTable("displacements", ctx([result("DEAD", undefined, -1)]));
    expect(plain.head[0]).toBe("Case");
    expect(plain.head[1]).not.toBe("Step");
    expect(plain.rows[0][0]).toBe("DEAD");
    const t = buildTable("displacements", ctx([result("DEAD", undefined, -1), result("EQX", 1, -2), result("EQX", 2, -3), result("ULS", "min", -4)]));
    expect(t.head.slice(0, 2)).toEqual(["Case", "Step"]);
    expect(t.qs.slice(0, 2)).toEqual([null, null]);
    expect(t.rows.map((r) => r.slice(0, 2))).toEqual([["DEAD", ""], ["EQX", 1], ["EQX", 2], ["ULS", "Min"]]);
  });
});

describe("diaphragm centre of mass tables", () => {
  const m = normalizeModel({ units: { force: "kN", length: "m" }, nodes: [{ id: "1", x: 0, y: 0, z: 3 }] });
  const motion = (ux: number) => ({ story: "S1", diaphragm: "D1", u: [ux, 0.002, 0.0003], point: [4, 3, 3], mass: [10, 10, 80], joint: "1" });
  const withRows = (id: string, step: CaseResult["step"], ux: number): CaseResult => ({ ...result(id, step, 0), diaphragm_cm: [motion(ux)] }) as CaseResult;

  it("gives each case's rows, with its step, and each mode's rows", () => {
    const cases = [withRows("WX", undefined, 0.005), withRows("ENV", "max", 0.006)];
    const t = buildTable("diaphragmCm", { model: m, results: null, cases, heads: cases, patterns: null, U: modelUnits(m) });
    expect(t.head.slice(0, 6)).toEqual(["Case", "Step", "Story", "Diaphragm", "UX (mm)", "UY (mm)"]);
    expect(t.rows).toEqual([
      ["WX", "", "S1", "D1", 0.005, 0.002, 0.0003, "1", 4, 3, 3, 10, 10, 80],
      ["ENV", "Max", "S1", "D1", 0.006, 0.002, 0.0003, "1", 4, 3, 3, 10, 10, 80],
    ]);
    const results = { modal: { id: "Modal", modes: [{ mode: 1, diaphragm_cm: [motion(-0.4)] }] } } as never;
    const modes = buildTable("modalDiaphragmCm", { model: m, results, cases: [], heads: [], patterns: null, U: modelUnits(m) });
    expect(modes.head[0]).toBe("Mode");
    expect(modes.rows).toEqual([[1, "S1", "D1", -0.4, 0.002, 0.0003, "1", 4, 3, 3, 10, 10, 80]]);
  });
});
