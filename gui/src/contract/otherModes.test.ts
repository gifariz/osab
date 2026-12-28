// The desktop app's modal cases after the first (docs/RESULTS_FORMAT.md, "Several modal cases"): the summary keeps
// their heads without shapes, so their modes are pending; a shape asked for by modal case and mode is put in place,
// and only a few shapes stay loaded across every modal case.

import { beforeEach, describe, expect, it } from "vitest";

import { useStore } from "../state/store";
import type { ModeResult, ModeShape, Results } from "../model/types";
import { LOADED_MODES, fromSummary, type ResultsSummary } from "./resultCases";

const head = (n: number) => ({ mode: n, period: 1 / n, frequency: n, circular_frequency: 2 * Math.PI * n, eigenvalue: 1, participation: [], mass_ratio: [], sum_mass_ratio: [] }) as unknown as ModeResult;
const summary = {
  title: "",
  units: { force: "kN", length: "m" },
  notes: [],
  cases: [],
  modal: { id: "Modal", modes: [head(1), head(2)], joints: ["1"] },
  other_modal: [{ id: "Modal-G", modes: [head(1), head(2)], joints: ["1"] }],
} as unknown as ResultsSummary;
const shape = (ux: number): ModeShape => [{ node: "1", ux, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }] as unknown as ModeShape;

describe("modal cases after the first on the desktop", () => {
  const get = useStore.getState;
  beforeEach(() => get().setResults(fromSummary(summary)));

  it("their modes come pending, with their periods", () => {
    const r: Results = fromSummary(summary);
    expect(r.other_modal?.[0].modes.map((m) => [m.mode, m.pending, m.shape])).toEqual([
      [1, true, []],
      [2, true, []],
    ]);
    expect(r.modal?.modes.every((m) => m.pending)).toBe(true);
  });

  it("a shape is put in place by modal case and mode, and only a few stay loaded across the cases", () => {
    const run = get().resultsRun;
    get().putModeShape(run, 1, shape(2), 0);
    expect(get().results!.other_modal![0].modes[1]).toMatchObject({ shape: shape(2), pending: false });
    expect(get().results!.modal!.modes[1].pending).toBe(true);
    get().putModeShape(run, 0, shape(1));
    expect(get().results!.modal!.modes[0]).toMatchObject({ shape: shape(1), pending: false });
    expect(get().loadedModes).toEqual(["0:1", 0]);
    expect(LOADED_MODES).toBe(2);
    // A third shape lets the oldest go.
    get().putModeShape(run, 0, shape(3), 0);
    expect(get().loadedModes).toEqual([0, "0:0"]);
    expect(get().results!.other_modal![0].modes[1]).toMatchObject({ shape: [], pending: true });
    expect(get().results!.other_modal![0].modes[0].pending).toBe(false);
    // A shape of an older run, or of a case that is not there, changes nothing.
    const before = get().results;
    get().putModeShape(run - 1, 1, shape(9), 0);
    get().putModeShape(run, 0, shape(9), 5);
    expect(get().results).toBe(before);
  });
});
