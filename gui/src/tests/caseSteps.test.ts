// Cases with steps in the app's results contract (the solver's shape:
// docs/RESULTS_FORMAT.md, `case_steps`, `saved`, `stopped`): the browser's summary leaves the steps' tables and
// histories with the full results and gives each result of such a case its `steps`; the step table and chosen
// histories are answered by case; a case with steps is stopped by its `stopped`, not by its level; a step's place
// along the case reads from the table.

import { describe, expect, it } from "vitest";

import { fromSummary, headOf, historiesOf, stepTableOf, summarize } from "../contract/resultCases";
import { caseStatus, stoppedLevel } from "../model/caseStatus";
import { normalizeModel } from "../model/ops";
import type { CaseResult, Results } from "../model/types";
import { resultKey } from "../scene/buildResultsScene";
import { statusText } from "../ui/caseStatus";
import { stepCoordinate } from "../ui/stepTables";

const result = (id: string, extra: Partial<CaseResult> = {}): CaseResult => ({ id, displacements: [], reactions: [], frames: [], links: [], ...extra }) as CaseResult;

/** A run with a plain case and a pushover PUSH: steps 0, 1, 3 (2 left out), its Max and Min; stopped short. */
const run = (stopped?: string): Results => ({
  title: "",
  units: { force: "kN", length: "m" },
  notes: [],
  cases: [
    result("DEAD"),
    ...[0, 1, 3].map((n) => result("PUSH", { step: n, saved: { step: { snapshot: true } }, level: 0.4 * n })),
    result("PUSH", { step: "max", saved: { bounds: { count: 3 } }, level: 1.2, ...(stopped ? { stopped } : {}) }),
    result("PUSH", { step: "min", saved: { bounds: { count: 3 } }, level: 0, ...(stopped ? { stopped } : {}) }),
  ],
  case_steps: [
    {
      case: "PUSH",
      coordinate: "level",
      rows: [0, 1, 3].map((n) => ({ number: n, flags: 1, level: 0.4 * n, time: 0, stage: 0, substep: 0 })),
      columns: [{ monitor: "roof", definition: { joint: "9", dof: "UX" } }, { monitor: "shear", definition: { base: "FX" } }],
      history: [
        [0, 0],
        [0.01, -40],
        [0.03, -55],
      ],
    },
  ],
});

describe("the browser's summary and requests", () => {
  it("leaves the steps out of the summary and gives each result of the case its steps", () => {
    const s = summarize(run());
    expect("case_steps" in s).toBe(false);
    expect(s.cases[0]).toEqual({ id: "DEAD" });
    for (const h of s.cases.slice(1)) expect(h.steps).toEqual({ count: 3, coordinate: "level" });
    expect(s.cases[1].saved).toEqual({ step: { snapshot: true } });
    expect(s.cases[4].saved).toEqual({ bounds: { count: 3 } });
    // Through the window's pending cases, the heads keep them.
    expect(fromSummary(s).cases[2].steps).toEqual({ count: 3, coordinate: "level" });
  });

  it("a run without cases with steps gives the summary it gave before", () => {
    const r = { ...run(), cases: [result("DEAD")], case_steps: undefined };
    const { case_steps: _, ...plain } = r;
    expect(JSON.stringify(summarize(r))).toBe(JSON.stringify({ ...plain, cases: [{ id: "DEAD" }] }));
  });

  it("answers the step table and chosen histories by any result of the case", () => {
    const r = run();
    for (const i of [1, 3, 5]) expect(stepTableOf(r, i)!.rows.map((x) => x.number)).toEqual([0, 1, 3]);
    expect(stepTableOf(r, 0)).toBeNull();
    expect(historiesOf(r, 4, ["shear", "roof"])).toEqual({
      columns: [{ monitor: "shear", definition: { base: "FX" } }, { monitor: "roof", definition: { joint: "9", dof: "UX" } }],
      rows: [
        [0, 0],
        [-40, 0.01],
        [-55, 0.03],
      ],
    });
    expect(historiesOf(r, 1)!.columns).toHaveLength(2);
    expect(historiesOf(r, 0)).toBeNull();
    expect(() => historiesOf(r, 1, ["nope"])).toThrow(/nope/);
  });

  it("step 0 (a case's start) keeps its number in its head and its key", () => {
    const c = result("PUSH", { step: 0, saved: { step: { snapshot: true } } });
    expect(headOf(c).step).toBe(0);
    expect(resultKey(c)).toBe("PUSH|0");
    expect(fromSummary(summarize(run())).cases.map((x) => x.step)).toEqual([undefined, 0, 1, 3, "max", "min"]);
  });

  it("a head keeps saved, stopped and steps", () => {
    const c = result("PUSH", { step: "max", saved: { bounds: { count: 3 } }, stopped: "why", steps: { count: 3, coordinate: "level" } });
    expect(headOf(c)).toEqual({ id: "PUSH", step: "max", saved: { bounds: { count: 3 } }, stopped: "why", steps: { count: 3, coordinate: "level" } });
  });
});

describe("the status of a case with steps", () => {
  const m = normalizeModel({ load_patterns: [{ id: "P" }], load_cases: [{ id: "PUSH", loads: [{ pattern: "P", scale: 1 }], nonlinear: { save: { min_steps: 3, max_steps: 10 } } }] });

  it("is finished at any level when it did not stop (its level is the load factor)", () => {
    const r = run();
    expect(stoppedLevel(r, "PUSH")).toBeUndefined();
    expect(caseStatus(m, r, "PUSH")).toEqual({ kind: "finished" });
  });

  it("is stopped, with its reason, when it stopped before its end", () => {
    const s = caseStatus(m, run("no balance at step 4"), "PUSH");
    expect(s).toEqual({ kind: "stoppedEarly", reason: "no balance at step 4" });
    expect(statusText(s)).toBe("Stopped before its end: no balance at step 4");
  });

  it("a step's place along the case reads from the table", () => {
    const table = { coordinate: "level" as const, rows: run().case_steps![0].rows };
    expect(stepCoordinate(table, 3)).toEqual({ key: "side.stepLevel", value: "1.2" });
    expect(stepCoordinate(table, 2)).toBeNull();
    expect(stepCoordinate({ coordinate: "stage", rows: [{ number: 0, flags: 1, level: 1, time: 0, stage: 2, substep: 0 }], stages: ["S1", "S2"] }, 0)).toEqual({ key: "side.stepStage", value: "S2" });
  });
});

describe("the time slider's step", () => {
  it("a step without kept values is shown as one transient result, replaced by the next, and never asked for", async () => {
    const { useStore } = await import("../state/store");
    const s = useStore.getState();
    const r: Results = { ...run(), cases: run().cases.map((c) => ({ ...c, steps: c.saved ? { count: 3, coordinate: "time" as const } : undefined })) };
    s.setResults(r);
    const shape = [{ node: "1", ux: 0.01, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 }];
    useStore.getState().putStepView(useStore.getState().resultsRun, "PUSH", 2, shape);
    let cases = useStore.getState().results!.cases;
    expect(cases).toHaveLength(r.cases.length + 1);
    expect(cases.at(-1)).toMatchObject({ id: "PUSH", step: 2, transient: true, displacements: shape, kinds: ["primary"] });
    expect(useStore.getState().display.caseId).toBe("PUSH|2");
    useStore.getState().putStepView(useStore.getState().resultsRun, "PUSH", 4, shape);
    cases = useStore.getState().results!.cases;
    expect(cases.filter((c) => c.transient).map((c) => c.step)).toEqual([4]);
    // A step of results that are gone is not put.
    useStore.getState().putStepView(useStore.getState().resultsRun - 1, "PUSH", 5, shape);
    expect(useStore.getState().results!.cases.filter((c) => c.transient).map((c) => c.step)).toEqual([4]);
  });
});
