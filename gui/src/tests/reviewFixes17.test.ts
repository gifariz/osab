// Review fixes (b-a5-17-fixes) unit tests covering items 1, 2, 3, 5a-d, 6, 7, 8 + Indonesian labels.

import { afterEach, describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import { judged } from "../model/equilibrium";
import {
  EditError,
  importPierCapacityList,
  newModel,
  parseCapacityListText,
  setAcceptance,
  setFrameHinges,
  setHistoryCase,
  setLoadCase,
  upsertHingeProperty,
} from "../model/ops";
import { showHingeDamping } from "../model/timeHistory";
import type { Model } from "../model/types";
import { hasFiberWalls, initialNonlinearEvents } from "../ui/dialogs/LoadPatternDialogs";
import { buildTable, hasTable } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";

function baseWallModel(): Model {
  const m = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3, 3] });
  // The stories of a drawn model are its grid's, as in a run.
  m.gui!.grid!.stories = [
    { label: "Base", z: 0 },
    { label: "S1", z: 3 },
    { label: "S2", z: 6 },
  ];
  m.materials = [
    { id: "C30", type: "concrete", E: 25e6, nu: 0.2, weight: 24, fc: 30_000 },
    { id: "S500", type: "steel", E: 200e6, nu: 0.3, weight: 78.5, fy: 500_000 },
  ];
  m.sections = [{ id: "COL400", A: 0.16, I22: 0.002133, I33: 0.002133, J: 0.0036, width: 0.4, depth: 0.4 }];
  m.area_sections = [{ id: "W250", type: "shell-thin", thickness: 0.25, material: "C30", property_type: "wall" }];
  m.nodes = [
    { id: "N1", x: 0, y: 0, z: 0 },
    { id: "N2", x: 2, y: 0, z: 0 },
    { id: "N3", x: 0, y: 0, z: 3 },
    { id: "N4", x: 2, y: 0, z: 3 },
    { id: "N5", x: 0, y: 0, z: 6 },
    { id: "N6", x: 2, y: 0, z: 6 },
  ];
  m.areas = [
    { id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1" },
    { id: "A2", nodes: ["N3", "N4", "N6", "N5"], section: "W250", pier: "P1" },
  ];
  m.load_patterns = [{ id: "DEAD", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] }];
  m.load_cases = [{ id: "GRAV", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }];
  m.time_functions = [{ id: "TF1", points: [[0, 0], [0.1, 1]] }];
  m.ground_motions = [{ id: "GM1", h1: "TF1", unit: 1, scale: 1 }];
  m.spectrum_functions = [{ id: "SP", damping: 0.05, points: [[0, 1], [2, 1]] }];
  m.history_cases = [
    {
      id: "TH1",
      type: "direct",
      nonlinear: true,
      continue_from: "GRAV",
      loads: [{ motion: "GM1" }],
      steps: { count: 10, dt: 0.01 },
    },
  ];
  m.load_combinations = [{ id: "MCE_MEAN", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }] }];
  m.record_sets = [{ id: "MCE", motions: ["GM1"], target: { function: "SP", scale: 1 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.2, 2], ratio: 0.9, mean: "MCE_MEAN" }];
  return m;
}

afterEach(() => setLang("en"));

describe("Fix 1: history damping.rayleigh.fibers preserves initial, tangent, and missing", () => {
  it("keeps 'initial', 'tangent', and missing when editing a history case time step", () => {
    const m = baseWallModel();

    for (const fibers of ["initial", "tangent", undefined] as const) {
      const m1 = setHistoryCase(m, "TH1", {
        ...m.history_cases![0],
        damping: { rayleigh: { mass: 0.1, stiffness: 0.005, ...(fibers ? { fibers } : {}) } },
      });
      // Edit time step and re-save
      const m2 = setHistoryCase(m1, "TH1", {
        ...m1.history_cases![0],
        steps: { count: 20, dt: 0.005 },
      });
      const r = m2.history_cases![0].damping!.rayleigh!;
      if (fibers === undefined) {
        expect("fibers" in r).toBe(false);
      } else {
        expect(r.fibers).toBe(fibers);
      }
    }
  });
});

describe("Fix 2 & Fix 3: data-only capacity entries & section-level capacity hinges", () => {
  it("skips data-only capacity entries (horizontal without capacity) in setAcceptance and allows editing them", () => {
    const m = baseWallModel();
    // Add data-only V2 entry with horizontal bar ratio and no capacity
    const withDataOnly = upsertHingeProperty(m, null, {
      id: "WALL_HBAR",
      type: "single",
      behaviour: "capacity",
      direction: "V2",
      horizontal: 0.003,
    });
    expect(withDataOnly.hinge_properties?.[0]).toMatchObject({ id: "WALL_HBAR", behaviour: "capacity", horizontal: 0.003 });
    expect("capacity" in withDataOnly.hinge_properties![0]).toBe(false);

    // Assign data-only entry to A1 -> setAcceptance must refuse as "needs at least one" (NOT "over wall")
    const mOnlyData: Model = {
      ...withDataOnly,
      areas: withDataOnly.areas.map((a) => (a.id === "A1" ? { ...a, hinges: [{ property: "WALL_HBAR" }] } : a)),
    };
    let errKey = "";
    try {
      setAcceptance(mOnlyData, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
      });
    } catch (e) {
      errKey = (e as EditError).key;
    }
    expect(errKey).toBe("err.accCapNeedsHinge");

    // Add a pier capacity on the same wall beside WALL_HBAR -> accepted!
    const mBoth: Model = {
      ...mOnlyData,
      hinge_properties: [
        ...(mOnlyData.hinge_properties ?? []),
        { id: "V2_P1", type: "single", behaviour: "capacity", direction: "V2", over: "pier", capacity: 500 },
      ],
      areas: mOnlyData.areas.map((a) =>
        a.id === "A1" ? { ...a, hinges: [{ property: "WALL_HBAR" }, { property: "V2_P1" }] } : a,
      ),
    };
    const accepted = setAcceptance(mBoth, {
      limit_states: [],
      checks: [{ id: "C1", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
    });
    expect(accepted.acceptance?.checks?.[0].quantity).toBe("capacity");
  });

  it("Fix 3: sees a capacity entry assigned on the area section only", () => {
    const m = baseWallModel();
    m.hinge_properties = [
      { id: "V2_SEC", type: "single", behaviour: "capacity", direction: "V2", over: "pier", capacity: 450 },
    ];
    m.area_sections[0].hinges = [{ property: "V2_SEC" }];
    // Areas have no per-area `hinges`, only inherited from W250
    const accepted = setAcceptance(m, {
      limit_states: [],
      checks: [{ id: "C_SEC", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
    });
    expect(accepted.acceptance?.checks?.[0].id).toBe("C_SEC");
  });
});

describe("Fix 5: capacity list import (duplicates, header rule, replace two V2 pier entries, legacy refusal)", () => {
  it("5a: lists earlier duplicate (pier, story) row as not used while last row wins", () => {
    const m = baseWallModel();
    const rows = parseCapacityListText("P1\tS1\t400\nP1\tS1\t600", {
      piers: new Set(["P1"]),
      stories: new Set(["S1", "S2"]),
    });
    const res = importPierCapacityList(m, rows);
    expect(res.matchedRows).toBe(1);
    expect(res.unmatched).toHaveLength(1);
    expect(res.unmatched[0]).toMatchObject({ line: 1, pier: "P1", story: "S1", capacityText: "400", reason: "duplicate" });
    const a1Prop = res.model.hinge_properties?.find((p) => p.id === res.model.areas[0].hinges?.[0].property);
    expect(a1Prop?.capacity).toBe(600);
  });

  it("5b: treats first row as header only when col 3 has no digit and col 1-2 are not a known pier and story", () => {
    const known = { piers: new Set(["P1"]), stories: new Set(["2F", "S1"]) };
    // True header -> skipped
    expect(parseCapacityListText("Pier\tStory\tCapacity\nP1\tS1\t500", known)).toHaveLength(1);
    // First row has digit in col 3 ("1,200") -> NOT a header, listed!
    const commaNum = parseCapacityListText("P1 2F 1,200", known);
    expect(commaNum).toHaveLength(1);
    expect(commaNum[0]).toMatchObject({ pier: "P1", story: "2F", capacityText: "1,200", capacity: null });
    // First row is a known pier & story with missing/text capacity -> NOT a header, listed!
    const missingCap = parseCapacityListText("P1\tS1\tTBD", known);
    expect(missingCap).toHaveLength(1);
    expect(missingCap[0]).toMatchObject({ pier: "P1", story: "S1", capacityText: "TBD", capacity: null });
    // First row with fewer than 3 columns -> NOT a header, listed!
    const shortRow = parseCapacityListText("P1\tS1", known);
    expect(shortRow).toHaveLength(1);
  });

  it("5c: replaces both existing V2 pier entries (top and bottom) with one new entry", () => {
    const m = baseWallModel();
    m.hinge_properties = [
      { id: "V2_TOP", type: "single", behaviour: "capacity", direction: "V2", over: "pier", capacity: 300 },
      { id: "V2_BOT", type: "single", behaviour: "capacity", direction: "V2", over: "pier", capacity: 350 },
      { id: "WALL_HBAR", type: "single", behaviour: "capacity", direction: "V2", horizontal: 0.0025 },
    ];
    m.areas[0].hinges = [
      { property: "WALL_HBAR" },
      { property: "V2_BOT", at: "bottom" },
      { property: "V2_TOP", at: "top" },
    ];
    const res = importPierCapacityList(m, parseCapacityListText("P1\tS1\t500"));
    const a1Hinges = res.model.areas[0].hinges ?? [];
    expect(a1Hinges).toHaveLength(2);
    expect(a1Hinges[0].property).toBe("WALL_HBAR");
    expect(a1Hinges[1].at).toBeUndefined();
    const assignedProp = res.model.hinge_properties?.find((p) => p.id === a1Hinges[1].property);
    expect(assignedProp?.capacity).toBe(500);
  });

  it("5d: refuses legacy wall_reinforcement model when migration is not ready yet", () => {
    const m = baseWallModel();
    m.area_sections[0].wall_reinforcement = { steel: "S500", vertical: 0.005 };
    let errKey = "";
    try {
      importPierCapacityList(m, parseCapacityListText("P1\tS1\t500"));
    } catch (e) {
      errKey = (e as EditError).key;
    }
    expect(errKey).toBe("err.hingeWallReinfConflict");
  });
});

describe("Fix 6: Assign > Frame Hinges fiber-frame placement uses offI + at * clear", () => {
  it("accepts non-overlapping fiber-frame hinges on a column with typed end offsets", () => {
    const m = baseWallModel();
    m.hinge_properties = [
      {
        id: "FF_COL",
        type: "fiber-frame",
        length: 0.5,
        section: {
          rectangle: {
            b: 0.4,
            h: 0.4,
            concrete: "C30",
            steel: "S500",
            cover: 0.04,
            bars: { area: 0.0003, count: [3, 3] },
          },
        },
      },
    ];
    // 3m column with typed end offsets i=0.6m, j=0.6m -> clear length = 1.8m (s in [0.6, 2.4]).
    // Two 0.5m hinges at at=0.25 (s = 0.6 + 0.45 = 1.05 -> [0.80, 1.30]) and at=0.75 (s = 0.6 + 1.35 = 1.95 -> [1.70, 2.20])
    // do not overlap (gap 0.40m). With the old bug (at * len = 0.75 -> clamped [0.6, 1.1] and 2.25 -> [1.9, 2.4]),
    // at=0.4 (sAlong=0.6+0.72=1.32 -> [1.07, 1.57]) and at=0.1 (sAlong=0.6+0.18=0.78 -> [0.60, 1.10]) is tight,
    // while at=0.35 (sAlong=1.23 -> [0.98, 1.48]) and at=0.65 (sAlong=1.77 -> [1.52, 2.02]) don't overlap under clear
    // (1.48 < 1.52), whereas at=0.35*3=1.05 [0.80, 1.30] vs at=0.25*3=0.75 [0.60, 1.10] behaved wrong.
    // Specifically test at=0.2 (s = 0.6 + 0.36 = 0.96 -> [0.71, 1.21]) and at=0.5 (s = 0.6 + 0.90 = 1.50 -> [1.25, 1.75]):
    // under offI + at*clear: [0.71, 1.21] & [1.25, 1.75] (valid, gap 0.04m);
    // under old bug (at*len): at=0.2 -> 0.6 -> clamped [0.6, 1.1], at=0.36 -> 1.08 -> [0.83, 1.33] (false overlap!).
    // Even clearer: at=0.1 (0.6 + 0.18 = 0.78 -> [0.60, 1.10]) and at=0.52 (0.6 + 0.936 = 1.536 -> [1.286, 1.786])
    // vs at=0.0 and at=0.38 (s = 0.6 + 0.684 = 1.284 -> [1.034, 1.534] overlaps [0.6, 1.1])
    // vs at=0.45 (s = 0.6 + 0.81 = 1.41 -> [1.16, 1.66]) and at=0.0 (s = 0.6 -> [0.60, 1.10]):
    // under offI + at*clear: [0.60, 1.10] & [1.16, 1.66] -> VALID (0.06m gap).
    // under old bug (at*len): at=0.45*3 = 1.35 -> [1.10, 1.60] (tight); with offI=0.8, offJ=0.2, clear=2.0:
    // at=0.0 -> [0.80, 1.30], at=0.40 -> offI+0.4*2.0 = 1.60 -> [1.35, 1.85] (VALID! gap 0.05m),
    // whereas old bug: at=0.40*3.0 = 1.20 -> [0.95, 1.45] which OVERLAPPED [0.80, 1.30] and falsely threw!
    m.frames = [
      {
        id: "C1",
        type: "frame",
        nodes: ["N1", "N3"],
        material: "C30",
        section: "COL400",
        end_offsets: { i: 0.8, j: 0.2 },
      },
    ];
    const res = setFrameHinges(m, ["C1"], [
      { property: "FF_COL", at: 0.0 },
      { property: "FF_COL", at: 0.4 },
    ]);
    expect(res.model.frames[0].hinges).toHaveLength(2);
  });
});

describe("Fix 7 & Fix 8 & Indonesian labels", () => {
  it("Fix 7b & 8 & Indonesian translations", () => {
    const m = baseWallModel();
    m.hinge_properties = [{ id: "FF1", type: "fiber-frame", length: 0.4 }];
    m.frames = [{ id: "C1", type: "frame", nodes: ["N1", "N3"], material: "C30", section: "COL400", hinges: [{ property: "FF1", at: 0 }] }];
    expect(showHingeDamping(m, true)).toBe(false);

    expect(judged({ applied: [], reactions: [], relative_error: 1.5e-6, residual: 0 }).ok).toBe(false);
    expect(judged({ applied: [], reactions: [], relative_error: 1.5e-6, residual: 0, limit: 1e-5 }).ok).toBe(true);

    setLang("id");
    expect(t("hc.fiberDefault")).toContain("sendi serat rangka");
    expect(t("hc.fiberInitial")).toBe("Kekakuan awal");
    expect(t("hc.fiberTangent")).toBe("Kekakuan tangen");
    expect(t("df.hlFfGridHint")).toContain("6 × 6");
    expect(t("df.hlImportReasonDup")).toContain("Tidak digunakan");
    expect(t("df.hlImportReasonColumns")).toBe("Lebih dari tiga kolom");
  });
});

describe("Follow-up review fixes (items 2, 4, 5, 6, 7, 8)", () => {
  it("Item 2: hasFiberWalls checks effective wall hinges (section rule overridden by capacity-only wall -> On)", () => {
    const m = baseWallModel();
    m.hinge_rules = [
      { id: "FW_RULE", type: "fiber-wall", thickness: { from: "section" }, concrete: { from: "section" }, steel: "S500", vertical: 0.005 },
    ];
    m.hinge_properties = [
      { id: "V2_CAP", type: "single", behaviour: "capacity", direction: "V2", over: "pier", capacity: 500 },
    ];
    m.area_sections = [
      { id: "W250", type: "shell-thin", thickness: 0.25, material: "C30", property_type: "wall", hinges: [{ property: "FW_RULE" }] },
    ];
    // Unused section with fiber rule -> false (Default On)
    m.areas = [];
    expect(hasFiberWalls(m)).toBe(false);
    expect(initialNonlinearEvents(m)).toBe("");

    // Only wall uses W250 but carries its own capacity-only hinge -> false (Default On)
    m.areas = [{ id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1", hinges: [{ property: "V2_CAP" }] }];
    expect(hasFiberWalls(m)).toBe(false);
    expect(initialNonlinearEvents(m)).toBe("");

    // Wall inheriting section's fiber rule -> true (Default Off)
    m.areas = [{ id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1" }];
    expect(hasFiberWalls(m)).toBe(true);
    expect(initialNonlinearEvents(m)).toBe("off");
  });

  it("Item 4: generated hinges table surfaces hingeLibrary.loadError instead of empty silent table", () => {
    const m = baseWallModel();
    const failed = { generated: [], errors: [], loadError: "hinge bridge unavailable" };
    expect(hasTable("generatedHinges", m, null, failed)).toBe(true);
    const tbl = buildTable("generatedHinges", {
      model: m,
      results: null,
      cases: [],
      heads: [],
      patterns: null,
      U: modelUnits(m),
      hingeLibrary: failed,
    });
    expect(tbl.rows).toEqual([]);
    expect(tbl.error).toContain("hinge bridge unavailable");
  });

  it("Item 5: judged returns the limit used and equilibrium texts name 1e-5 or 1e-6 (en and id)", () => {
    const eqCustom = judged({ applied: [], reactions: [], relative_error: 1.5e-6, residual: 0, limit: 1e-5 });
    expect(eqCustom.ok).toBe(true);
    expect(eqCustom.limit).toBe(1e-5);
    const okEn = t("side.equilibriumOk", { error: eqCustom.error.toExponential(1), residual: eqCustom.residual.toExponential(1), limit: eqCustom.limit.toExponential() });
    expect(okEn).toContain("1e-5");
    expect(okEn).not.toContain("1e-6");

    const eqDefault = judged({ applied: [], reactions: [], relative_error: 1.5e-6, residual: 0 });
    expect(eqDefault.ok).toBe(false);
    expect(eqDefault.limit).toBe(1e-6);
    const badEn = t("side.equilibriumBad", { error: eqDefault.error.toExponential(1), residual: eqDefault.residual.toExponential(1), limit: eqDefault.limit.toExponential() });
    expect(badEn).toContain("1e-6");

    setLang("id");
    expect(t("side.equilibriumOk", { error: "1.5e-6", residual: "0.0e+0", limit: eqCustom.limit.toExponential() })).toContain("1e-5");
    expect(t("side.equilibriumBad", { error: "1.5e-6", residual: "0.0e+0", limit: eqDefault.limit.toExponential() })).toContain("1e-6");
  });

  it("Item 6: capacity list rejects rows with more than three non-empty columns ('P1,2F,1,200' and 'P1 2F 1 200')", () => {
    const m = baseWallModel();
    m.stories = [
      { id: "1F", z: 3 },
      { id: "2F", z: 6 },
    ];
    const parsed = parseCapacityListText("P1,2F,1,200\nP1 2F 1 200");
    expect(parsed).toHaveLength(2);
    const res = importPierCapacityList(m, parsed);
    expect(res.matchedRows).toBe(0);
    expect(res.assignedAreas).toBe(0);
    expect(res.unmatched).toHaveLength(2);
    expect(res.unmatched.map((u) => u.reason)).toEqual(["columns", "columns"]);
  });

  it("Item 7: static nonlinear case refuses iterations.stall 'off', direct history keeps 'off'", () => {
    const m = baseWallModel();
    m.load_patterns = [{ id: "DEAD", type: "dead", self_weight: 0, node_loads: [], frame_loads: [], area_loads: [] }];
    m.time_functions = [{ id: "TF1", points: [[0, 0], [1, 1]] }];

    // Static nonlinear case refuses stall: "off"
    expect(() =>
      setLoadCase(m, null, {
        id: "NL_STAT",
        loads: [{ pattern: "DEAD", scale: 1 }],
        nonlinear: { iterations: { stall: "off" as unknown as number } },
      }),
    ).toThrow(EditError);

    // Direct history case still accepts stall: "off"
    const withHist = setHistoryCase(m, null, {
      id: "DH1",
      type: "direct",
      nonlinear: true,
      steps: { count: 5, dt: 0.01 },
      loads: [{ pattern: "DEAD", function: "TF1", scale: 1 }],
      iterations: { stall: "off" },
    });
    expect(withHist.history_cases?.find((c) => c.id === "DH1")?.iterations?.stall).toBe("off");
  });

  it("Item 8: capacity-only entry accepts horizontal bar ratio 0", () => {
    const m = baseWallModel();
    const saved = upsertHingeProperty(m, null, {
      id: "V_H0",
      type: "single",
      behaviour: "capacity",
      direction: "V2",
      horizontal: 0,
    });
    expect(saved.hinge_properties?.find((p) => p.id === "V_H0")?.horizontal).toBe(0);
    expect(() =>
      upsertHingeProperty(m, null, {
        id: "V_HNEG",
        type: "single",
        behaviour: "capacity",
        direction: "V2",
        horizontal: -0.01,
      }),
    ).toThrow(EditError);
    expect(() =>
      upsertHingeProperty(m, null, {
        id: "V_H1",
        type: "single",
        behaviour: "capacity",
        direction: "V2",
        horizontal: 1,
      }),
    ).toThrow(EditError);
  });
});
