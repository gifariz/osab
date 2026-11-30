// The automatic lateral loads of a case (code seismic and wind patterns): drawn at their points in
// Display > Automatic Lateral Loads, and listed in the Automatic Lateral Loads table. Both read the case's head, so
// they show before any of the case's values is loaded.

import { describe, expect, it } from "vitest";

import { pendingCase } from "../ipc/resultCases";
import { newModel, withStories } from "../model/ops";
import type { CaseResult, LateralLoad, Model, Results } from "../model/types";
import { modelUnits } from "../units/display";
import { buildTable, hasTable, TABLE_KINDS } from "../ui/tables/tableData";
import { buildResultsScene, type ResultsSceneOptions } from "./buildResultsScene";
import { RESULT_COLORS } from "./palette";

const model = (): Model => newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [3, 3] });

/** A case as a run's summary gives it: its rows of lateral loads and no values yet. */
const head = (id: string, rows: LateralLoad[], step?: number): CaseResult => pendingCase({ id, ...(step ? { step } : {}), lateral_loads: rows });

function setup() {
  const m = model();
  const [, s1, s2] = withStories(m).stories!.map((s) => s.id);
  const rows: LateralLoad[] = [
    { pattern: "WX", story: s1, diaphragm: "D1", fx: 10, fy: 0, mz: -3, x: 4, y: 2 },
    { pattern: "WX", story: s2, fx: 0, fy: -5, mz: 0, x: 1, y: 1 },
  ];
  const r: Results = { title: "", units: m.units, notes: [], cases: [head("WX", rows), head("DEAD", [])] };
  return { m, r, rows, s1, s2 };
}

const opts = (caseId: string, view: ResultsSceneOptions["view"] = { kind: "3d", at: 0 }): ResultsSceneOptions => ({
  view,
  mode: "lateral",
  caseId,
  component: "M3",
  scale: 1,
  size: 10,
  showValues: true,
  tensionSide: true,
});

describe("Display > Automatic Lateral Loads", () => {
  it("draws each row at its point on its story's level: an arrow per force, a double arrow for MZ, the values beside it", () => {
    const { m, r } = setup();
    const { scene, maxValue } = buildResultsScene(m, r, opts("WX"));
    expect(scene.points.map((p) => p.position)).toEqual([
      [4, 2, 3],
      [1, 1, 6],
    ]);
    expect(scene.points.every((p) => p.color === RESULT_COLORS.lateral)).toBe(true);
    // FX +10 points in +X into its point; FY -5 points in -Y; MZ -3 is a double arrow down (right-hand rule).
    const round = (p: number[]) => p.map((v) => +v.toFixed(9));
    expect(scene.arrows.map((a) => ({ ...a, tail: round(a.tail), head: round(a.head) }))).toEqual([
      { tail: [3, 2, 3], head: [4, 2, 3], color: RESULT_COLORS.lateral, anchor: [4, 2, 3] },
      { tail: [4, 2, 3], head: [4, 2, 2.2], color: RESULT_COLORS.lateral, double: true, anchor: [4, 2, 3] },
      { tail: [1, 2, 6], head: [1, 1, 6], color: RESULT_COLORS.lateral, anchor: [1, 1, 6] },
    ]);
    expect(scene.labels.map((l) => l.text)).toEqual(["FX 10\nMZ -3", "FY -5"]);
    expect(maxValue).toBe(10);
  });

  it("shows in a plan view only the rows of its level; a case without rows draws nothing", () => {
    const { m, r } = setup();
    expect(buildResultsScene(m, r, opts("WX", { kind: "plan", at: 6 })).scene.points.map((p) => p.position)).toEqual([[1, 1, 6]]);
    const none = buildResultsScene(m, r, opts("DEAD")).scene;
    expect([none.points, none.arrows, none.labels]).toEqual([[], [], []]);
  });

  it("names the pattern first when the case has several, and leaves out a row whose story the model does not have", () => {
    const { m, s1 } = setup();
    const rows: LateralLoad[] = [
      { pattern: "EX", story: s1, diaphragm: "D1", fx: 8, fy: 0, mz: 0, x: 3, y: 3 },
      { pattern: "WX", story: s1, diaphragm: "D1", fx: 2, fy: 0, mz: 0, x: 3, y: 4 },
      { pattern: "WX", story: "Gone", fx: 1, fy: 0, mz: 0, x: 0, y: 0 },
    ];
    const r: Results = { title: "", units: m.units, notes: [], cases: [head("ALL", rows)] };
    expect(buildResultsScene(m, r, opts("ALL")).scene.labels.map((l) => l.text)).toEqual(["EX\nFX 8", "WX\nFX 2"]);
  });
});

describe("the Automatic Lateral Loads table", () => {
  it("lists every chosen case's rows from the cases' summaries, the joints in no diaphragm as (none)", () => {
    const { m, r, s1, s2 } = setup();
    const ctx = { model: m, results: r, cases: [], heads: r.cases, patterns: null, U: modelUnits(m) };
    const t = buildTable("lateralLoads", ctx);
    expect(t.head).toEqual(["Case", "Pattern", "Story", "Diaphragm", "FX (kN)", "FY (kN)", "MZ (kN·m)", "X (m)", "Y (m)"]);
    expect(t.qs).toEqual([null, null, null, null, "force", "force", "moment", "distance", "distance"]);
    expect(t.rows).toEqual([
      ["WX", "WX", s1, "D1", 10, 0, -3, 4, 2],
      ["WX", "WX", s2, "(none)", 0, -5, 0, 1, 1],
    ]);
    // No values to load: it is not a table of a kind.
    expect(TABLE_KINDS.lateralLoads).toBeUndefined();
  });

  it("gets a Step column for a step of a multi-step case, and is offered only when a case has rows", () => {
    const { m, r, s1 } = setup();
    const step: CaseResult = head("WALL", [{ pattern: "WALL", story: s1, diaphragm: "D1", fx: 1, fy: 2, mz: 0.5, x: 3, y: 3 }], 2);
    const ctx = { model: m, results: r, cases: [], heads: [step], patterns: null, U: modelUnits(m) };
    const t = buildTable("lateralLoads", ctx);
    expect(t.head.slice(0, 3)).toEqual(["Case", "Step", "Pattern"]);
    expect(t.rows[0].slice(0, 3)).toEqual(["WALL", 2, "WALL"]);
    expect(hasTable("lateralLoads", m, r)).toBe(true);
    expect(hasTable("lateralLoads", m, { ...r, cases: [head("DEAD", [])] })).toBe(false);
    expect(hasTable("lateralLoads", m, null)).toBe(false);
  });
});
