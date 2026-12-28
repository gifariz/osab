// Buckling results in the app: the factors
// table, and the buckling case and mode a view shows (the one named, else the first).

import { describe, expect, it } from "vitest";

import { normalizeModel } from "../model/ops";
import type { Results } from "../model/types";
import { bucklingOf } from "../scene/buildResultsScene";
import { buildTable, hasTable } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";

const shape = (ux: number) => [{ node: "1", ux, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }];
const results = { title: "", units: { force: "kN", length: "m" }, notes: [], cases: [], buckling: [
  { id: "BK", modes: [{ mode: 1, factor: 12.5, shape: shape(1) }, { mode: 2, factor: -30, shape: shape(-1) }] },
  { id: "BK2", modes: [{ mode: 1, factor: 4, shape: shape(0.5) }] },
] } as Results;

describe("buckling results", () => {
  it("the factors table lists each case's modes and factors, and shows only with buckling results", () => {
    const m = normalizeModel({});
    const t = buildTable("bucklingFactors", { model: m, results, cases: [], heads: [], patterns: null, U: modelUnits(m) });
    expect(t.head).toEqual(["Case", "Mode", "Buckling factor"]);
    expect(t.rows).toEqual([["BK", 1, 12.5], ["BK", 2, -30], ["BK2", 1, 4]]);
    expect(hasTable("bucklingFactors", m, results)).toBe(true);
    expect(hasTable("bucklingFactors", m, { ...results, buckling: undefined })).toBe(false);
  });

  it("a view shows the case and mode named, else the first", () => {
    expect(bucklingOf(results, "BK", 2)!.factor).toBe(-30);
    expect(bucklingOf(results, "BK2", 1)!.factor).toBe(4);
    expect(bucklingOf(results, null, undefined)!.factor).toBe(12.5);
    expect(bucklingOf(results, "NONE", 9)!.factor).toBe(12.5);
    expect(bucklingOf({}, null, 1)).toBeUndefined();
  });
});

describe("buckling shapes on request (the desktop app)", () => {
  it("a summary without shapes gives pending shapes; a shape put in place is drawn, for its run only", async () => {
    const { fromSummary } = await import("../contract/resultCases");
    const { useStore } = await import("../state/store");
    const summary = { title: "", units: { force: "kN", length: "m" }, notes: [], cases: [], buckling: [{ id: "BK", joints: ["1"], modes: [{ mode: 1, factor: 12.5 }, { mode: 2, factor: -30 }] }] };
    const r = fromSummary(summary as never);
    expect(r.buckling![0].modes.map((m) => [m.pending, m.shape.length])).toEqual([[true, 0], [true, 0]]);
    useStore.getState().setResults(r);
    const run = useStore.getState().resultsRun;
    useStore.getState().putBucklingShape(run, 0, 1, shape(-1));
    expect(useStore.getState().results!.buckling![0].modes[1]).toMatchObject({ mode: 2, pending: false, shape: shape(-1) });
    expect(bucklingOf(useStore.getState().results!, "BK", 2)!.shape).toEqual(shape(-1));
    useStore.getState().putBucklingShape(run - 1, 0, 0, shape(1));
    expect(useStore.getState().results!.buckling![0].modes[0].pending).toBe(true);
  });
});
