// Tests for Piece 6: Component States, Fiber Wall Strains, Acceptance Ratios tables and Hinge States view.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import { KIND_FIELDS } from "../../contract/resultCases";
import { normalizeModel } from "../../model/ops";
import type { AcceptanceResults, CaseResult, Results } from "../../model/types";
import { buildResultsScene, hingeLimitColor, RESULT_COLORS } from "../../scene/buildResultsScene";
import { modelUnits } from "../../units/display";
import { CASE_TABLES, TABLE_KINDS, TABLE_TREE, buildAcceptanceTables, buildTable, hasTable } from "./tableData";

const baseModel = () =>
  normalizeModel({
    units: { force: "kN", length: "m" },
    materials: [{ id: "S", E: 200e6, nu: 0.3 }],
    sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
      { id: "3", x: 4, y: 0, z: 3 },
    ],
    hinge_properties: [
      {
        id: "H1",
        direction: "M3",
        backbone: [
          [0, 0],
          [0.002, 40],
          [0.02, 50],
        ],
        hysteresis: "kinematic",
        limits: { IO: 0.005, LS: 0.015 },
      },
    ],
    frames: [
      { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R", hinges: [{ at: 0.1, property: "H1" }] },
    ],
    links: [{ id: "L1", type: "linear", nodes: ["2", "3"], property: "LP1" }],
    link_properties: [
      {
        id: "LP1",
        stiffness: { U1: 10000 },
        nonlinear: {
          U1: {
            law: "plastic",
            backbone: [
              [0, 0],
              [0.01, 100],
              [0.05, 110],
            ],
            hysteresis: "kinematic",
            limits: { IO: 0.02 },
          },
        },
      },
    ],
    limit_states: [{ id: "IO" }, { id: "LS" }],
    acceptance: {
      checks: [
        { id: "CHK_H", quantity: "hinge", over: "MEAN", statistic: "mean", limit_state: "IO" },
      ],
    },
  });

const singleStepCase: CaseResult = {
  id: "PUSH",
  step: 5,
  displacements: [],
  reactions: [],
  frames: [],
  links: [],
  components: [
    { element: "L1", direction: "U1", deformation: 0.012, force: 105, plastic: 0.002, tangent: 250, branch: 2 },
    { element: "~hinge0", direction: "R3", deformation: 0.008, force: 44, plastic: 0.006, tangent: 555, branch: 2 },
    { element: "W1", direction: "fiber.1", deformation: -0.001, force: -50, plastic: -0.0005, tangent: 0, branch: 3 },
  ],
  fiber_walls: [
    {
      element: "W1",
      axial: -1200,
      moment: 450,
      concrete_compression: -0.0025,
      concrete_tension: 0.0001,
      steel_compression: -0.0021,
      steel_tension: 0.0042,
    },
  ],
};

const envelopeCase: CaseResult = {
  id: "TH",
  step: "max",
  displacements: [],
  reactions: [],
  frames: [],
  links: [],
  components: [
    { element: "~hinge0", direction: "R3", deformation: 0.018, force: 48, plastic: 0.016, tangent: 555, branch: 2, steps: [42, 41, 42, 10] },
  ],
  fiber_walls: [
    {
      element: "W1",
      axial: -1500,
      moment: 600,
      concrete_compression: -0.0031,
      concrete_tension: 0.0002,
      steel_compression: -0.0028,
      steel_tension: 0.0065,
      steps: [12, 34, 34, 15, 34, 35],
    },
  ],
};

const baseResults = (cases: CaseResult[]): Results => ({
  title: "",
  units: { force: "kN", length: "m" },
  notes: [],
  cases,
  mesh: {
    joints: [],
    shells: [],
    frames: [],
    edge_constraints: [],
    hinge_links: { "~hinge0": ["C1", 0] },
  },
});

describe("Component States, Fiber Wall Strains and Acceptance Ratios tables", () => {
  it("registers the tables in the tree, CASE_TABLES, TABLE_KINDS and KIND_FIELDS, and hides them without rows", () => {
    const m = baseModel();
    const mNoLimits = normalizeModel({ units: { force: "kN", length: "m" }, nodes: [{ id: "1" }] });
    const r = baseResults([singleStepCase]);
    const rEmpty = baseResults([{ id: "D", displacements: [], reactions: [], frames: [] }]);

    expect(TABLE_TREE.some((g) => g.items.some((x) => typeof x !== "string" && x.items.includes("componentStates") && x.items.includes("fiberWalls")))).toBe(true);
    expect(TABLE_TREE.some((g) => g.items.includes("acceptance"))).toBe(true);
    expect(CASE_TABLES).toEqual(expect.arrayContaining(["componentStates", "fiberWalls"]));
    expect(TABLE_KINDS.componentStates).toBe("primary");
    expect(TABLE_KINDS.fiberWalls).toBe("primary");
    expect(KIND_FIELDS.primary).toEqual(expect.arrayContaining(["components", "fiber_walls"]));

    expect(hasTable("componentStates", m, r)).toBe(true);
    expect(hasTable("fiberWalls", m, r)).toBe(true);
    expect(hasTable("acceptance", m, r)).toBe(true);

    expect(hasTable("componentStates", m, rEmpty)).toBe(false);
    expect(hasTable("fiberWalls", m, rEmpty)).toBe(false);
    expect(hasTable("acceptance", mNoLimits, rEmpty)).toBe(false);
    expect(hasTable("componentStates", m, null)).toBe(false);
    expect(hasTable("fiberWalls", m, null)).toBe(false);
    expect(hasTable("acceptance", m, null)).toBe(false);
  });

  it("builds Component States with hinge naming via mesh.hinge_links, excludes fiber rows, and converts display units", () => {
    const m = baseModel();
    const r = baseResults([singleStepCase]);
    const U = modelUnits(m);
    const d = buildTable("componentStates", { model: m, results: r, cases: [singleStepCase], heads: [singleStepCase], patterns: null, U });

    expect(d.head).toEqual([
      "Case",
      "Step",
      "Element",
      "Direction",
      "Deformation (mm / rad)",
      "Force (kN / kN·m)",
      "Plastic (mm / rad)",
      "Tangent (kN/m / kN·m/rad)",
      "Branch",
    ]);
    // Fiber row W1 / fiber.1 is excluded; only L1 and C1 (0.1) remain.
    expect(d.rows).toHaveLength(2);
    // Link L1 (U1 translational): 0.012 m -> 12 mm, 0.002 m -> 2 mm, 250 kN/m stays 250 kN/m.
    expect(d.rows[0]).toEqual(["PUSH", 5, "L1", "U1", 12, 105, 2, 250, 2]);
    // Frame hinge ~hinge0 -> named by frame and `at`, NOT ~hinge0; rotational R3 stays rad, kN·m, kN·m/rad.
    expect(d.rows[1]).toEqual(["PUSH", 5, "C1 (0.1)", "R3", 0.008, 44, 0.006, 555, 2]);
  });

  it("adds Max/Min step columns for Component States and Fiber Wall Strains", () => {
    const m = baseModel();
    const r = baseResults([envelopeCase]);
    const U = modelUnits(m);

    const cs = buildTable("componentStates", { model: m, results: r, cases: [envelopeCase], heads: [envelopeCase], patterns: null, U });
    expect(cs.head).toEqual([
      "Case",
      "Step",
      "Element",
      "Direction",
      "Deformation (rad)",
      "Moment (kN·m)",
      "Plastic (rad)",
      "Tangent (kN·m/rad)",
      "Branch",
      "Deformation step",
      "Force step",
      "Plastic step",
      "Tangent step",
    ]);
    expect(cs.rows).toEqual([["TH", "Max", "C1 (0.1)", "R3", 0.018, 48, 0.016, 555, 2, 42, 41, 42, 10]]);

    const fw = buildTable("fiberWalls", { model: m, results: r, cases: [envelopeCase], heads: [envelopeCase], patterns: null, U });
    expect(fw.head).toEqual([
      "Case",
      "Step",
      "Wall",
      "Axial (kN)",
      "Moment (kN·m)",
      "Concrete compression",
      "Concrete tension",
      "Steel compression",
      "Steel tension",
      "Axial step",
      "Moment step",
      "Concrete compression step",
      "Concrete tension step",
      "Steel compression step",
      "Steel tension step",
    ]);
    expect(fw.qs).toEqual([null, null, null, "force", "moment", null, null, null, null, null, null, null, null, null, null]);
    expect(fw.rows).toEqual([["TH", "Max", "W1", -1500, 600, -0.0031, 0.0002, -0.0028, 0.0065, 12, 34, 34, 15, 34, 35]]);
  });

  it("builds Acceptance Ratios Checks, Story Drifts, and Components sub-tables from a real engine acceptance.json", () => {
    const m = baseModel();
    const U = modelUnits(m);
    // Generated from __fixtures__/acceptance-model.json via `node gui/scripts/make-acceptance-fixture.mjs`.
    const fixturePath = fileURLToPath(new URL("./__fixtures__/acceptance.json", import.meta.url));
    const engineAcc = JSON.parse(readFileSync(fixturePath, "utf8")) as AcceptanceResults;

    const { checks, drifts, components } = buildAcceptanceTables(engineAcc, m, U);
    expect(checks.rows).toHaveLength(2);
    expect(checks.rows[0]).toEqual([
      "CHK_COMP",
      "Components",
      "MEAN_SET",
      "Mean",
      "IO",
      "OK",
      engineAcc.checks[0].largest_ratio,
      2,
      "",
    ]);
    expect(checks.warnRows?.[0]).toBe(true);
    expect(checks.rows[1]).toEqual([
      "CHK_DRIFT",
      "Story drift",
      "MEAN_SET",
      "Max",
      "",
      "OK",
      engineAcc.checks[1].largest_ratio,
      1,
      "",
    ]);
    expect(checks.warnRows?.[1]).toBe(true);

    // Story Drifts sub-table populates `dir` from DriftRatio.dir and marks exceeding drift rows as warnings.
    const d0 = engineAcc.checks[1].drifts![0];
    const d1 = engineAcc.checks[1].drifts![1];
    expect(drifts.rows).toEqual([
      ["CHK_DRIFT", "S1", "X", d0.demand, d0.limit, d0.usage_ratio, "TH1", ""],
      ["CHK_DRIFT", "S1", "Y", d1.demand, d1.limit, d1.usage_ratio, "TH1", ""],
    ]);
    expect(drifts.warnRows).toEqual([true, false]);

    // Components table uses a dedicated Unit column instead of a mixed Demand/Limit header suffix.
    expect(components.head[7]).toBe("Demand");
    expect(components.head[8]).toBe("Limit");
    expect(components.head[9]).toBe("Unit");
    expect(components.head[13]).toBe("Note");

    // Link row (U1 -> mm), Hinge row (R3 -> rad, "@ 0.1"), and Wall fiber rows ("concrete"/"steel" -> "mm/mm"),
    // with governing-time formatting ("0.1 s", "0.05 s") and warning flags on exceeding rows.
    const linkIdx = components.rows.findIndex((r) => r[0] === "CHK_COMP" && r[1] === "Link" && r[5] === "-");
    expect(linkIdx).toBeGreaterThanOrEqual(0);
    const linkRow = components.rows[linkIdx];
    expect(linkRow[4]).toBe("U1");
    expect(linkRow[7]).toBeCloseTo(engineAcc.checks[0].components![1].demand * 1000, 9);
    expect(linkRow[8]).toBe(5);
    expect(linkRow[9]).toBe("mm");
    expect(linkRow[12]).toBe("0.1 s");
    expect(components.warnRows?.[linkIdx]).toBe(true);

    const hingeIdx = components.rows.findIndex((r) => r[0] === "CHK_COMP" && r[1] === "Hinge" && r[5] === "-");
    expect(hingeIdx).toBeGreaterThanOrEqual(0);
    const hingeRow = components.rows[hingeIdx];
    expect(hingeRow[3]).toBe("@ 0.1");
    expect(hingeRow[4]).toBe("R3");
    expect(hingeRow[9]).toBe("rad");
    expect(hingeRow[12]).toBe("0.1 s");
    expect(components.warnRows?.[hingeIdx]).toBe(true);

    const concIdx = components.rows.findIndex((r) => r[0] === "CHK_COMP" && r[1] === "Wall fiber" && r[4] === "concrete" && r[5] === "+");
    expect(concIdx).toBeGreaterThanOrEqual(0);
    const concRow = components.rows[concIdx];
    expect(concRow[3]).toBe("Fiber 3");
    expect(concRow[9]).toBe("mm/mm");
    expect(concRow[12]).toBe("0.05 s");
    expect(components.warnRows?.[concIdx]).toBe(false);

    const steelIdx = components.rows.findIndex((r) => r[0] === "CHK_COMP" && r[1] === "Wall fiber" && r[4] === "steel" && r[5] === "+");
    expect(steelIdx).toBeGreaterThanOrEqual(0);
    const steelRow = components.rows[steelIdx];
    expect(steelRow[3]).toBe("Fiber 5");
    expect(steelRow[9]).toBe("mm/mm");
    expect(steelRow[12]).toBe("0.05 s");
    expect(components.warnRows?.[steelIdx]).toBe(false);
  });

  it("formats unfinished checks and stopped records in Acceptance Ratios sub-tables", () => {
    const m = baseModel();
    const U = modelUnits(m);
    const acc: AcceptanceResults = {
      checks: [
        {
          id: "CHK_UNFIN",
          quantity: "story_drift",
          at: "end",
          over: "MEAN_EQ",
          statistic: "mean",
          status: "did_not_finish",
          above_one: 0,
          unfinished: [{ case: "PUSH_STOP", step_reached: 12, message: "convergence failed" }],
        },
      ],
      cases: [
        {
          case: "PUSH_STOP",
          status: "stopped",
          step_reached: 12,
          message: "convergence failed",
          above_one: 0,
        },
        {
          case: "TH2",
          status: "stopped",
          step_reached: 120,
          time_reached: 1.2,
          message: "substep too small",
          above_one: 0,
        },
      ],
    };

    const { checks, components } = buildAcceptanceTables(acc, m, U);
    expect(checks.rows).toEqual([
      ["CHK_UNFIN", "Story drift (end)", "MEAN_EQ", "Mean", "", "Did not finish", "", 0, "PUSH_STOP: convergence failed (step 12)"],
    ]);
    expect(checks.warnRows).toEqual([false]);
    expect(components.rows).toEqual([
      ["PUSH_STOP", "Stopped", "", "", "", "", "", "", "", "", "", "PUSH_STOP", "12", "convergence failed"],
      ["TH2", "Stopped", "", "", "", "", "", "", "", "", "", "TH2", "120 (1.2 s)", "substep too small"],
    ]);
    expect(components.warnRows).toEqual([false, false]);
  });

  it("compares plastic deformation (not total deformation) on a numbered step in Hinge States", () => {
    const m = baseModel();
    const stepCase: CaseResult = {
      id: "PUSH",
      step: 5,
      displacements: [],
      reactions: [],
      frames: [],
      components: [
        // Total deformation 0.0025 > IO (0.002), but plastic 0.0005 < IO (0.002).
        { element: "~hinge0", direction: "R3", deformation: 0.0025, force: 30, plastic: 0.0005, tangent: 500, branch: 1 },
      ],
    };
    const acc: AcceptanceResults = {
      checks: [],
      cases: [
        {
          case: "PUSH",
          status: "ok",
          largest_ratio: 2.0,
          above_one: 1,
          components: [
            { kind: "hinge", element: "C1", hinge: 0, at: 0.1, direction: "R3", sign: "+", limit_state: "IO", demand: 0.004, limit: 0.002, usage_ratio: 2.0, exceeds: true, governing_case: "PUSH" },
            { kind: "hinge", element: "C1", hinge: 0, at: 0.1, direction: "R3", sign: "+", limit_state: "LS", demand: 0.004, limit: 0.05, usage_ratio: 0.08, exceeds: false, governing_case: "PUSH" },
          ],
        },
      ],
    };
    const below = buildResultsScene(m, baseResults([stepCase]), {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "PUSH|5",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
      acceptance: acc,
    });
    expect(below.scene.points[0].color).toBe(RESULT_COLORS.failed);

    // Once plastic exceeds IO (0.003 > 0.002) while below LS (0.05), dot turns IO colour.
    const stepPastIo: CaseResult = {
      ...stepCase,
      components: [{ element: "~hinge0", direction: "R3", deformation: 0.005, force: 35, plastic: 0.003, tangent: 200, branch: 2 }],
    };
    const pastIo = buildResultsScene(m, baseResults([stepPastIo]), {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "PUSH|5",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
      acceptance: acc,
    });
    expect(pastIo.scene.points[0].color).toBe(hingeLimitColor(0, 2));
  });

  it("places hinge dots along the clear length between end offsets and labels no-limits and unavailable states", () => {
    const m = normalizeModel({
      ...baseModel(),
      hinge_properties: [
        ...baseModel().hinge_properties!,
        {
          id: "H_NOLIM",
          type: "moment-rotation",
          direction: "M3",
          points: [[0, 20], [0.02, 25]],
          beyond_last: "extrapolate",
          hysteresis: "kinematic",
        },
      ],
      frames: [
        {
          id: "C1",
          type: "frame",
          nodes: ["1", "2"],
          material: "S",
          section: "R",
          end_offsets: { i: 0.3, j: 0.6 },
          hinges: [
            { at: 0, property: "H1" },
            { at: 0.5, property: "H_NOLIM" },
            { at: 1, property: "H1" },
          ],
        },
      ],
    });
    const r = baseResults([envelopeCase]);
    const acc: AcceptanceResults = {
      checks: [],
      cases: [
        {
          case: "TH",
          status: "ok",
          largest_ratio: 0.5,
          above_one: 0,
          components: [
            { kind: "hinge", element: "C1", hinge: 0, at: 0, direction: "R3", sign: "+", limit_state: "IO", demand: 0.001, limit: 0.005, usage_ratio: 0.2, exceeds: false, governing_case: "TH" },
            { kind: "hinge", element: "C1", hinge: 2, at: 1, direction: "R3", sign: "+", limit_state: "IO", demand: 0.001, limit: 0.005, usage_ratio: 0.2, exceeds: false, governing_case: "TH" },
          ],
        },
      ],
    };
    const out = buildResultsScene(m, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
      acceptance: acc,
    });
    // Clear span from z = 0.3 to z = 2.4 (length 2.1): at 0 -> 0.3, at 0.5 -> 1.35, at 1 -> 2.4.
    expect(out.scene.points.map((pt) => pt.position[2])).toEqual([
      expect.closeTo(0.3, 9),
      expect.closeTo(1.35, 9),
      expect.closeTo(2.4, 9),
    ]);
    // Hinge without limits uses its own neutral colour and legend entry.
    expect(out.scene.points[1].color).toBe(RESULT_COLORS.link);
    expect(out.hingeLegend?.map((x) => x.label)).toEqual(["Below IO", "IO", "LS", "No limits"]);

    // When acceptance fails to load or the case is absent (e.g. a combination), legend shows Not available.
    const failed = buildResultsScene(m, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
      acceptance: null,
      acceptanceFailed: true,
    });
    expect(failed.hingeLegend?.map((x) => x.label)).toEqual(["Not available"]);
  });

  it("colours hinge dots by highest passed limit state (or yielded when no limits) and builds a legend", () => {
    const m = baseModel();
    const r = baseResults([envelopeCase]);
    const acc: AcceptanceResults = {
      checks: [],
      cases: [
        {
          case: "TH",
          status: "ok",
          largest_ratio: 1.2,
          above_one: 2,
          components: [
            { kind: "hinge", element: "C1", hinge: 0, at: 0.1, direction: "R3", sign: "+", limit_state: "IO", demand: 0.018, limit: 0.005, usage_ratio: 3.6, exceeds: true, governing_case: "TH" },
            { kind: "hinge", element: "C1", hinge: 0, at: 0.1, direction: "R3", sign: "+", limit_state: "LS", demand: 0.018, limit: 0.015, usage_ratio: 1.2, exceeds: true, governing_case: "TH" },
          ],
        },
      ],
    };
    const out = buildResultsScene(m, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
      acceptance: acc,
    });
    expect(out.scene.points).toHaveLength(1);
    expect(out.scene.points[0].color).toBe(hingeLimitColor(1, 2));
    expect(out.hingeLegend?.map((x) => x.label)).toEqual(["Below IO", "IO", "LS"]);

    // Without limits: yielded hinge (plastic != 0) uses negative/yielded colour; elastic uses grey.
    const mNoLim = normalizeModel({
      ...baseModel(),
      limit_states: [],
      acceptance: undefined,
      hinge_properties: [{ ...baseModel().hinge_properties![0], limits: undefined }],
    });
    const yielded = buildResultsScene(mNoLim, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 5,
    });
    expect(yielded.scene.points[0].color).toBe(RESULT_COLORS.negative);
    expect(yielded.hingeLegend?.map((x) => x.label)).toEqual(["Elastic", "Yielded"]);
  });

  it("builds Status Bands sub-table from real engine acceptance.json and formats unfinished sets", () => {
    const fixtureModelPath = fileURLToPath(new URL("./__fixtures__/acceptance-model.json", import.meta.url));
    const fixtureAccPath = fileURLToPath(new URL("./__fixtures__/acceptance.json", import.meta.url));
    const m = normalizeModel(JSON.parse(readFileSync(fixtureModelPath, "utf8")));
    const engineAcc = JSON.parse(readFileSync(fixtureAccPath, "utf8")) as AcceptanceResults;
    const U = modelUnits(m);

    expect(engineAcc.bands?.length).toBeGreaterThan(0);
    const { bands } = buildAcceptanceTables(engineAcc, m, U);
    expect(bands.head).toEqual([
      "Over",
      "Kind",
      "Element",
      "Hinge",
      "Direction",
      "Sign",
      "Mean band",
      "Mean governing",
      "TH1",
      "Note",
    ]);
    const cliComps = engineAcc.bands![0].components ?? [];
    expect(bands.rows).toHaveLength(cliComps.length);
    // Link L1 and Hinge C1 (@ 0.1) reached IO in the real engine output; wall fibers are below IO.
    const linkRow = bands.rows.find((r) => r[1] === "Link" && r[2] === "L1");
    expect(linkRow).toBeDefined();
    expect(linkRow![0]).toBe("MEAN_SET");
    expect(linkRow![4]).toBe("U1");
    expect(linkRow![5]).toBe("");
    expect(linkRow![6]).toBe("IO");
    expect(linkRow![7]).toContain("TH1");
    expect(linkRow![8]).toBe("IO");

    const hingeRow = bands.rows.find((r) => r[1] === "Hinge" && r[2] === "C1");
    expect(hingeRow).toBeDefined();
    expect(hingeRow![3]).toBe("@ 0.1");
    expect(hingeRow![6]).toBe("IO");

    const wallRow = bands.rows.find((r) => r[1] === "Wall fiber" && r[2] === "W1" && r[4] === "concrete" && r[5] === "-");
    expect(wallRow).toBeDefined();
    expect(wallRow![6]).toBe("Below IO");
    // Concrete tension limits are information only: the engine gives them no status band, so no row.
    expect(bands.rows.find((r) => r[1] === "Wall fiber" && r[4] === "concrete" && r[5] === "+")).toBeUndefined();

    // Unfinished record set row names its unfinished records.
    const unfinAcc: AcceptanceResults = {
      checks: [],
      cases: [],
      bands: [
        {
          over: "MEAN_EQ",
          status: "did_not_finish",
          unfinished: [{ case: "TH2", time_reached: 1.5, message: "stopped early" }],
        },
      ],
    };
    const { bands: unfinBands } = buildAcceptanceTables(unfinAcc, m, U);
    expect(unfinBands.rows).toEqual([["MEAN_EQ", "Did not finish", "", "", "", "", "TH2: stopped early (1.5 s)"]]);
  });

  it("colours hinges, links, and fiber-wall panels by status band in limit_states order and skips components without limits", () => {
    const fixtureModelPath = fileURLToPath(new URL("./__fixtures__/acceptance-model.json", import.meta.url));
    const fixtureAccPath = fileURLToPath(new URL("./__fixtures__/acceptance.json", import.meta.url));
    const raw = JSON.parse(readFileSync(fixtureModelPath, "utf8"));
    // Add an extra link, extra hinge, and extra wall without limits to verify they are skipped.
    raw.nodes.push(
      { id: "8", x: 10, y: 0, z: 0 },
      { id: "9", x: 10, y: 0, z: 3 },
      { id: "10", x: 12, y: 0, z: 0 },
      { id: "11", x: 12, y: 0, z: 3 },
    );
    raw.links.push({ id: "L_NOLIM", type: "rigid", nodes: ["8", "9"] });
    raw.areas.push({ id: "W_NOLIM", nodes: ["8", "10", "11", "9"], section: "W250" });
    raw.hinge_properties.push({
      id: "H_NOLIM",
      type: "moment-rotation",
      direction: "M3",
      points: [[0, 20], [0.02, 25]],
      beyond_last: "extrapolate",
      hysteresis: "kinematic",
    });
    raw.frames[0].hinges.push({ at: 0.9, property: "H_NOLIM" });

    const m = normalizeModel(raw);
    const engineAcc = JSON.parse(readFileSync(fixtureAccPath, "utf8")) as AcceptanceResults;
    const r = baseResults([envelopeCase]);

    const out = buildResultsScene(m, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 10,
      acceptance: engineAcc,
      hingeBand: { over: "MEAN_SET", stat: "mean" },
    });

    // Only C1 hinge 0 (with limits) and L1 midpoint are drawn as points; H_NOLIM and L_NOLIM are skipped.
    const hingePts = out.scene.points.filter((pt) => pt.pick?.kind === "frame");
    const linkPts = out.scene.points.filter((pt) => pt.pick?.kind === "link");
    const linkLines = out.scene.lines.filter((ln) => ln.pick?.kind === "link");
    const wallMeshes = out.scene.meshes.filter((ms) => ms.pick?.kind === "area");
    expect(hingePts).toHaveLength(1);
    expect(hingePts[0].color).toBe(hingeLimitColor(0, 1));
    expect(linkPts).toHaveLength(1);
    expect(linkPts[0].pick?.id).toBe("L1");
    expect(linkLines).toHaveLength(1);
    expect(linkLines[0].color).toBe(hingeLimitColor(0, 1));
    // Only W1 (in bands) is drawn; W_NOLIM is skipped.
    expect(wallMeshes.length).toBeGreaterThan(0);
    expect(wallMeshes.every((ms) => ms.pick?.id === "W1")).toBe(true);
    expect(wallMeshes[0].color).toBe(RESULT_COLORS.failed);
    expect(out.hingeLegend).toEqual([
      { label: "Below IO", color: RESULT_COLORS.failed },
      { label: "IO", color: hingeLimitColor(0, 1) },
    ]);

    // Multi-level limit_states order: legend follows model.limit_states order and picks worst band across materials/signs.
    const m3 = normalizeModel({ ...raw, limit_states: [{ id: "IO" }, { id: "LS" }, { id: "CP" }] });
    const multiAcc: AcceptanceResults = {
      checks: [],
      cases: [],
      bands: [
        {
          over: "MEAN_SET",
          status: "ok",
          components: [
            {
              kind: "hinge",
              element: "C1",
              hinge: 0,
              at: 0.1,
              direction: "R3",
              set: [{ statistic: "mean", band: "LS", demand: 0.01, governing_case: "TH1" }],
              records: [{ case: "TH1", band: "CP", demand: 0.02 }],
            },
            {
              kind: "wall_fiber",
              element: "W1",
              direction: "concrete",
              sign: "-",
              set: [{ statistic: "mean", band: "IO", demand: 0.002, governing_case: "TH1" }],
              records: [{ case: "TH1", band: null, demand: 0.001 }],
            },
            {
              kind: "wall_fiber",
              element: "W1",
              direction: "steel",
              sign: "+",
              set: [{ statistic: "mean", band: "CP", demand: 0.02, governing_case: "TH1" }],
              records: [{ case: "TH1", band: "LS", demand: 0.01 }],
            },
          ],
        },
      ],
    };
    const meanOut = buildResultsScene(m3, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 10,
      acceptance: multiAcc,
      hingeBand: { over: "MEAN_SET", stat: "mean" },
    });
    expect(meanOut.hingeLegend?.map((x) => x.label)).toEqual(["Below IO", "IO", "LS", "CP"]);
    expect(meanOut.scene.points.find((pt) => pt.pick?.kind === "frame")?.color).toBe(hingeLimitColor(1, 3));
    expect(meanOut.scene.meshes.find((ms) => ms.pick?.id === "W1")?.color).toBe(hingeLimitColor(2, 3));

    const recOut = buildResultsScene(m3, r, {
      view: { kind: "3d", at: 0 },
      mode: "hinges",
      caseId: "TH|max",
      component: "M3",
      scale: 1,
      showValues: false,
      tensionSide: true,
      size: 10,
      acceptance: multiAcc,
      hingeBand: { over: "MEAN_SET", record: "TH1" },
    });
    expect(recOut.scene.points.find((pt) => pt.pick?.kind === "frame")?.color).toBe(hingeLimitColor(2, 3));
    expect(recOut.scene.meshes.find((ms) => ms.pick?.id === "W1")?.color).toBe(hingeLimitColor(1, 3));
  });
});
