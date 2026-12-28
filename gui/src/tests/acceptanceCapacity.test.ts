// Capacity acceptance checks (`quantity: "capacity"`), capacity-list import
// (pier, story, capacity -> one capacity-only V2 entry over pier per distinct capacity),
// `forces[].property` and `forces[].x` in tables, and Indonesian labels.
// (Live CLI parity against force check `piers` lives in `gui/e2e/acceptance-capacity.spec.ts`.)

import { describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import {
  EditError,
  importPierCapacityList,
  newModel,
  parseCapacityListText,
  setAcceptance,
  storyOfArea,
} from "../model/ops";
import type { AcceptanceResults, Model } from "../model/types";
import { buildAcceptanceTables } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";

/** Two-pier (P1, P2), two-story (S1, S2) shear wall model with gravity + 1 nonlinear direct history record set. */
function twoPierTwoStoryModel(): Model {
  const m = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3, 3] });
  m.stories = [
    { id: "Base", z: 0 },
    { id: "S1", z: 3 },
    { id: "S2", z: 6 },
  ];
  m.gui!.grid!.stories = m.stories.map((s) => ({ label: s.id, z: s.z }));
  m.materials = [
    {
      id: "C30",
      type: "concrete",
      E: 25e6,
      nu: 0.2,
      weight: 24,
      fc: 30_000,
      nonlinear: {
        hysteresis: "concrete",
        points: [
          [-0.005, -20_000],
          [-0.002, -30_000],
          [0, 0],
          [0.0001, 2_500],
          [0.001, 0],
        ],
      },
    },
    {
      id: "S500",
      type: "steel",
      E: 200e6,
      nu: 0.3,
      weight: 78.5,
      fy: 500_000,
      nonlinear: {
        hysteresis: "kinematic",
        points: [
          [-0.05, -550_000],
          [-0.0025, -500_000],
          [0, 0],
          [0.0025, 500_000],
          [0.05, 550_000],
        ],
      },
    },
  ];
  m.area_sections = [
    {
      id: "W250",
      type: "shell-thin",
      thickness: 0.25,
      material: "C30",
      property_type: "wall",
      hinges: [{ property: "FW_RULE" }],
    },
  ];
  m.hinge_rules = [
    {
      id: "FW_RULE",
      type: "fiber-wall",
      thickness: { from: "section" },
      concrete: { from: "section" },
      steel: "S500",
      vertical: 0.005,
    },
  ];
  m.nodes = [
    // Pier P1 at y = 0, x in [0, 2]
    { id: "N1", x: 0, y: 0, z: 0 },
    { id: "N2", x: 2, y: 0, z: 0 },
    { id: "N3", x: 0, y: 0, z: 3 },
    { id: "N4", x: 2, y: 0, z: 3 },
    { id: "N5", x: 0, y: 0, z: 6 },
    { id: "N6", x: 2, y: 0, z: 6 },
    // Pier P2 at y = 4, x in [0, 2]
    { id: "N7", x: 0, y: 4, z: 0 },
    { id: "N8", x: 2, y: 4, z: 0 },
    { id: "N9", x: 0, y: 4, z: 3 },
    { id: "N10", x: 2, y: 4, z: 3 },
    { id: "N11", x: 0, y: 4, z: 6 },
    { id: "N12", x: 2, y: 4, z: 6 },
  ];
  m.areas = [
    { id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1" },
    { id: "A2", nodes: ["N3", "N4", "N6", "N5"], section: "W250", pier: "P1" },
    { id: "A3", nodes: ["N7", "N8", "N10", "N9"], section: "W250", pier: "P2" },
    { id: "A4", nodes: ["N9", "N10", "N12", "N11"], section: "W250", pier: "P2" },
  ];
  m.load_patterns = [
    {
      id: "DEAD",
      type: "dead",
      self_weight: 1.0,
      node_loads: [
        { node: "N5", fz: -50 },
        { node: "N6", fz: -50 },
        { node: "N11", fz: -50 },
        { node: "N12", fz: -50 },
      ],
      frame_loads: [],
      area_loads: [],
    },
  ];
  m.load_cases = [
    {
      id: "GRAV",
      loads: [{ pattern: "DEAD", scale: 1 }],
      nonlinear: {},
    },
  ];
  m.spectrum_functions = [{ id: "SP", damping: 0.05, points: [[0.0, 1.0], [2.0, 1.0]] }];
  m.time_functions = [{ id: "TF1", points: [[0, 0], [0.05, 5], [0.1, 5], [0.15, 0]] }];
  m.ground_motions = [{ id: "GM1", h1: "TF1", unit: 1.0, scale: 1.0 }];
  m.history_cases = [
    {
      id: "TH1",
      type: "direct",
      nonlinear: true,
      continue_from: "GRAV",
      loads: [{ motion: "GM1" }],
      steps: { count: 8, dt: 0.02 },
    },
  ];
  m.load_combinations = [{ id: "MCE_MEAN", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }] }];
  m.record_sets = [{ id: "MCE", motions: ["GM1"], target: { function: "SP", scale: 1 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.2, 2.0], ratio: 0.9, mean: "MCE_MEAN" }];
  m.supports = [
    { node: "N1", fix: "fixed" },
    { node: "N2", fix: "fixed" },
    { node: "N7", fix: "fixed" },
    { node: "N8", fix: "fixed" },
  ];
  m.pier_labels = [{ id: "P1" }, { id: "P2" }];
  return m;
}

describe("capacity checks & capacity-list import", () => {
  it("imports a two-pier, two-story list with deduplication, preserves section hinges, and reports unmatched rows", () => {
    const base = twoPierTwoStoryModel();
    expect(storyOfArea(base, base.areas[0])).toBe("S1");
    expect(storyOfArea(base, base.areas[1])).toBe("S2");

    const text = [
      "Pier\tStory\tCapacity",
      "P1\tS1\t500",
      "P1\tS2\t300",
      "P2\tS1\t500",
      "P2\tS2\t300",
      "P99\tS1\t200",
      "P1\tS99\t200",
      "P1\tS1\t-10",
    ].join("\n");
    const parsed = parseCapacityListText(text);
    expect(parsed).toHaveLength(7);

    const res = importPierCapacityList(base, parsed);
    expect(res.matchedRows).toBe(4);
    expect(res.assignedAreas).toBe(4);
    // Only 2 distinct capacities (500 and 300) -> 2 capacity-only V2 over-pier entries
    expect(res.createdProperties).toHaveLength(2);
    expect(res.unmatched).toHaveLength(3);
    expect(res.unmatched.map((u) => [u.pier, u.story, u.reason])).toEqual([
      ["P99", "S1", "pier"],
      ["P1", "S99", "story"],
      ["P1", "S1", "capacity"],
    ]);

    const props = res.model.hinge_properties ?? [];
    expect(props).toHaveLength(2);
    for (const p of props) {
      expect(p.type).toBe("single");
      expect(p.behaviour).toBe("capacity");
      expect(p.direction).toBe("V2");
      expect(p.over).toBe("pier");
    }

    // Every wall keeps its section's fiber-wall hinge ("FW_RULE") AND gets its imported V2 capacity hinge.
    for (const a of res.model.areas) {
      expect(a.hinges?.some((h) => h.property === "FW_RULE")).toBe(true);
      expect(a.hinges).toHaveLength(2);
    }
    expect(res.model.areas[0].hinges?.[1].property).toBe(res.model.areas[2].hinges?.[1].property);
    expect(res.model.areas[1].hinges?.[1].property).toBe(res.model.areas[3].hinges?.[1].property);
  });

  it("mirrors solver refusals for quantity: 'capacity' checks", () => {
    const base = twoPierTwoStoryModel();

    // Refused when model has no capacity-only hinge assignment
    expect(() =>
      setAcceptance(base, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
      }),
    ).toThrowError(EditError);
    try {
      setAcceptance(base, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
      });
    } catch (e) {
      expect((e as EditError).key).toBe("err.accCapNeedsHinge");
    }

    // Refused when an area has a capacity-only hinge with over: "wall" (or omitted)
    const withWallOver: Model = {
      ...base,
      hinge_properties: [
        { id: "V_WALL", type: "single", behaviour: "capacity", direction: "V2", capacity: 400, over: "wall" },
      ],
      areas: base.areas.map((a, idx) => (idx === 0 ? { ...a, hinges: [{ property: "V_WALL" }] } : a)),
    };
    try {
      setAcceptance(withWallOver, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", over: "MCE_MEAN", statistic: "mean" }],
      });
      expect.unreachable();
    } catch (e) {
      expect((e as EditError).key).toBe("err.accCapWallOverNotBuilt");
    }

    // Refused when gamma <= 0 or phi <= 0
    const withPierCap = importPierCapacityList(base, parseCapacityListText("P1\tS1\t500")).model;
    try {
      setAcceptance(withPierCap, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", gamma: 0, over: "MCE_MEAN", statistic: "mean" }],
      });
      expect.unreachable();
    } catch (e) {
      expect((e as EditError).key).toBe("err.accGamma");
    }
    try {
      setAcceptance(withPierCap, {
        limit_states: [],
        checks: [{ id: "C1", quantity: "capacity", phi: -0.5, over: "MCE_MEAN", statistic: "mean" }],
      });
      expect.unreachable();
    } catch (e) {
      expect((e as EditError).key).toBe("err.accPhi");
    }
    const withPhi = (phi: number) => () =>
      setAcceptance(withPierCap, { limit_states: [], checks: [{ id: "C1", quantity: "capacity", phi, over: "MCE_MEAN", statistic: "mean" }] });
    expect(withPhi(1)().acceptance?.checks?.[0].phi).toBe(1);
    expect(withPhi(1.2)).toThrowError(expect.objectContaining({ key: "err.accPhi" }));
  });

  it("shows property on capacity rows (omitted on force-only rows) and x with station in acceptance tables", () => {
    const base = twoPierTwoStoryModel();
    const U = modelUnits(base);

    // Force-only results: no property column; frame row shows station + x
    const forceOnly: AcceptanceResults = {
      cases: [],
      checks: [
        {
          id: "F1",
          quantity: "force",
          force: "V2",
          over: "MCE_MEAN",
          statistic: "mean",
          status: "ok",
          above_one: 0,
          largest_ratio: 0.5,
          forces: [
            {
              kind: "frame",
              element: "B1",
              station: 2,
              x: 1.5,
              force: "V2",
              gravity: 10,
              demand: 50,
              capacity: 100,
              usage_ratio: 0.5,
              governing_case: "TH1",
              exceeds: false,
            },
          ],
        },
      ],
    };
    const tForce = buildAcceptanceTables(forceOnly, base, U);
    expect(tForce.forces.head).not.toContain(t("col.property"));
    const locIdx = tForce.forces.head.indexOf(t("col.location"));
    expect(tForce.forces.rows[0][locIdx]).toBe("#2 (x = 1.5 m)");

    // Capacity results: property column shown, x shown when present, omitted when unknown
    const capAcc: AcceptanceResults = {
      cases: [],
      checks: [
        {
          id: "CAP1",
          quantity: "capacity",
          over: "MCE_MEAN",
          statistic: "mean",
          status: "ok",
          above_one: 0,
          largest_ratio: 0.6,
          forces: [
            {
              kind: "pier",
              element: "P1",
              story: "S1",
              at: "bottom",
              force: "V2",
              property: "V2-500",
              gravity: 0,
              demand: 300,
              capacity: 500,
              usage_ratio: 0.6,
              governing_case: "TH1",
              exceeds: false,
            },
            {
              kind: "frame",
              element: "C1",
              station: 0,
              force: "V2",
              property: "COL_V2",
              gravity: 0,
              demand: 100,
              capacity: 200,
              usage_ratio: 0.5,
              governing_case: "TH1",
              exceeds: false,
            },
          ],
        },
      ],
    };
    const tCap = buildAcceptanceTables(capAcc, base, U);
    expect(tCap.checks.rows[0][1]).toBe(t("acc.qty.capacity"));
    const propIdx = tCap.forces.head.indexOf(t("col.property"));
    expect(propIdx).toBeGreaterThan(-1);
    expect(tCap.forces.rows[0][propIdx]).toBe("V2-500");
    expect(tCap.forces.rows[1][propIdx]).toBe("COL_V2");
    expect(tCap.forces.rows[1][tCap.forces.head.indexOf(t("col.location"))]).toBe("#0");
  });

  it("Indonesian labels are present for capacity check and import UI", () => {
    try {
      setLang("id");
      expect(t("acc.qty.capacity")).toBe("Kapasitas");
      expect(t("df.hlImportCap")).toBe("Impor Daftar Kapasitas…");
      expect(t("err.accCapNeedsHinge", { id: "C1" })).toContain("khusus kapasitas");
      expect(t("err.accCapWallOverNotBuilt", { id: "C1", area: "A1" })).toContain("belum tersedia");
    } finally {
      setLang("en");
    }
  });
});
