import { describe, expect, it } from "vitest";

import { fromKnM, toKnM } from "../model/fileUnits";
import { normalizeModel } from "../model/ops";
import { setFrameHinges } from "../model/ops/assigns";
import { upsertHingeProperty, upsertHingeRule } from "../model/ops/props";
import { setHistoryCase } from "../model/ops/time";
import { frameHasFiberAndMomentHinges, dampsHingeSegments } from "../model/hingeLibrary";
import { buildTable, hasTable } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";
import { en } from "../i18n/en";
import { id as idDict } from "../i18n/id";
import type { HingeProperty, HingeRule, Model } from "../model/types/model";
import type { Results } from "../model/types/results";

function columnModel(): Model {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    dimension: "3D",
    materials: [
      {
        id: "C30",
        type: "concrete",
        E: 25e6,
        nu: 0.2,
        fc: 30_000,
        nonlinear: { hysteresis: "concrete", points: [[-0.003, -30_000], [-0.002, -30_000], [0, 0], [0.0001, 2_000]] },
      },
      {
        id: "S500",
        type: "steel",
        E: 200e6,
        nu: 0.3,
        fy: 500_000,
        nonlinear: { hysteresis: "kinematic", points: [[-0.05, -550_000], [-0.0025, -500_000], [0, 0], [0.0025, 500_000], [0.05, 550_000]] },
      },
    ],
    sections: [{ id: "COL", shape: "rectangle", width: 0.4, depth: 0.4, material: "C30", A: 0.16, I22: 0.4 ** 4 / 12, I33: 0.4 ** 4 / 12, J: 0.0036 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    frames: [{ id: "C1", nodes: ["1", "2"], section: "COL" }],
    supports: [{ node: "1", fix: "fixed" }],
    time_functions: [{ id: "EQ", points: [[0, 0], [0.1, 1], [0.2, 0]] }],
  });
}

const sampleRectProp: HingeProperty = {
  id: "FF1",
  type: "fiber-frame",
  actions: ["P", "M2", "M3"],
  length: 0.4,
  section: {
    rectangle: {
      b: 0.4,
      h: 0.5,
      concrete: "C30",
      steel: "S500",
      cover: 0.04,
      bars: { area: 0.000314, count: [4, 4] },
      fibers: [6, 6],
      bars_out_of_concrete: true,
    },
  },
};

const sampleListedProp: HingeProperty = {
  id: "FF_LIST",
  type: "fiber-frame",
  actions: ["P", "M3"],
  length: 0.3,
  section: {
    fibers: [
      { y: -0.15, z: 0, area: 0.001, material: "S500" },
      { y: 0, z: 0, area: 0.1, material: "C30" },
      { y: 0.15, z: 0, area: 0.001, material: "S500" },
    ],
  },
};

const sampleRule: HingeRule = {
  id: "FF_RULE",
  type: "fiber-frame",
  actions: ["P", "M2", "M3"],
  length: 0.4,
  section: {
    rectangle: {
      b: { from: "section" },
      h: 0.5,
      concrete: { from: "section" },
      steel: "S500",
      cover: 0.04,
      bars: { area: 0.000314, count: [3, 4] },
      fibers: [8, 8],
    },
  },
};

describe("fiber-frame hinge: unit round trips", () => {
  it("round-trips fiber-frame definitions and rules in kN,m and N,mm", () => {
    const base = {
      ...columnModel(),
      hinge_properties: [sampleRectProp, sampleListedProp],
      hinge_rules: [sampleRule],
    };

    for (const units of [
      { force: "kN" as const, length: "m" as const },
      { force: "N" as const, length: "mm" as const },
    ]) {
      const fileModel = fromKnM(base, units.force, units.length) as Model;
      const scaleL = units.length === "mm" ? 1000 : 1;
      const scaleA = scaleL * scaleL;

      const fRect = fileModel.hinge_properties![0];
      expect(fRect.length).toBeCloseTo(0.4 * scaleL, 6);
      expect(fRect.section!.rectangle!.b).toBeCloseTo(0.4 * scaleL, 6);
      expect(fRect.section!.rectangle!.h).toBeCloseTo(0.5 * scaleL, 6);
      expect(fRect.section!.rectangle!.cover).toBeCloseTo(0.04 * scaleL, 6);
      expect(fRect.section!.rectangle!.bars.area).toBeCloseTo(0.000314 * scaleA, 6);

      const fListed = fileModel.hinge_properties![1];
      expect(fListed.section!.fibers![0].y).toBeCloseTo(-0.15 * scaleL, 6);
      expect(fListed.section!.fibers![0].area).toBeCloseTo(0.001 * scaleA, 6);

      const fRule = fileModel.hinge_rules![0];
      expect(fRule.length).toBeCloseTo(0.4 * scaleL, 6);
      expect(fRule.section!.rectangle!.b).toEqual({ from: "section" });
      expect(fRule.section!.rectangle!.h as number).toBeCloseTo(0.5 * scaleL, 6);
      expect(fRule.section!.rectangle!.cover).toBeCloseTo(0.04 * scaleL, 6);
      expect(fRule.section!.rectangle!.bars!.area).toBeCloseTo(0.000314 * scaleA, 6);

      const back = toKnM(fileModel).model as Model;
      expect(back.hinge_properties![0].length).toBeCloseTo(0.4, 9);
      expect(back.hinge_properties![0].section!.rectangle!.b).toBeCloseTo(0.4, 9);
      expect(back.hinge_properties![0].section!.rectangle!.bars.area).toBeCloseTo(0.000314, 9);
      expect(back.hinge_properties![1].section!.fibers![0].y).toBeCloseTo(-0.15, 9);
      expect(back.hinge_properties![1].section!.fibers![0].area).toBeCloseTo(0.001, 9);
      expect(back.hinge_rules![0].section!.rectangle!.b).toEqual({ from: "section" });
      expect(back.hinge_rules![0].section!.rectangle!.h as number).toBeCloseTo(0.5, 9);
    }
  });
});

describe("fiber-frame hinge: mirrored solver refusals", () => {
  it("refuses invalid fiber-frame definitions", () => {
    const m = columnModel();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, behaviour: "capacity" })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, length: 0 })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, length: -0.2 })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, actions: ["M2", "M3"] })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, actions: ["P"] })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, actions: ["P", "M3", "M3"] })).toThrow();
    expect(() => upsertHingeProperty(m, null, { ...sampleRectProp, section: {} })).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleRectProp,
        section: { rectangle: sampleRectProp.section!.rectangle, fibers: sampleListedProp.section!.fibers },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleRectProp,
        section: { rectangle: { ...sampleRectProp.section!.rectangle!, cover: 0.25 } },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleRectProp,
        section: { rectangle: { ...sampleRectProp.section!.rectangle!, bars: { area: 0.0003, count: [1, 2] } } },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleRectProp,
        section: { rectangle: { ...sampleRectProp.section!.rectangle!, fibers: [0, 6] } },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleRectProp,
        section: { rectangle: { ...sampleRectProp.section!.rectangle!, concrete: "" } },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleListedProp,
        section: { fibers: [] },
      }),
    ).toThrow();
    expect(() =>
      upsertHingeProperty(m, null, {
        ...sampleListedProp,
        section: { fibers: [{ y: 0, z: 0, area: 0, material: "C30" }] },
      }),
    ).toThrow();
    expect(upsertHingeProperty(m, null, sampleRectProp).hinge_properties).toHaveLength(1);
    expect(upsertHingeProperty(m, null, sampleListedProp).hinge_properties).toHaveLength(1);
  });

  it("refuses invalid fiber-frame rules", () => {
    const m = columnModel();
    expect(() => upsertHingeRule(m, null, { ...sampleRule, behaviour: "capacity" })).toThrow();
    expect(() => upsertHingeRule(m, null, { ...sampleRule, length: 0 })).toThrow();
    expect(() => upsertHingeRule(m, null, { ...sampleRule, actions: ["M3"] })).toThrow();
    expect(() => upsertHingeRule(m, null, { ...sampleRule, section: {} })).toThrow();
    expect(() =>
      upsertHingeRule(m, null, {
        ...sampleRule,
        section: { rectangle: { ...sampleRule.section!.rectangle!, steel: "" } },
      }),
    ).toThrow();
    expect(upsertHingeRule(m, null, sampleRule).hinge_rules).toHaveLength(1);
  });

  it("refuses clear-length overflow and overlapping removed lengths on a frame", () => {
    let m = upsertHingeProperty(columnModel(), null, { ...sampleRectProp, id: "FF_LONG", length: 2.0 });
    m = upsertHingeProperty(m, null, { ...sampleRectProp, id: "FF_MID", length: 1.0 });

    expect(() =>
      setFrameHinges(m, ["C1"], [
        { property: "FF_LONG", at: 0.1 },
        { property: "FF_LONG", at: 0.9 },
      ]),
    ).toThrow(/hingeFfExceedsClear/);

    expect(() =>
      setFrameHinges(m, ["C1"], [
        { property: "FF_MID", at: 0.45 },
        { property: "FF_MID", at: 0.55 },
      ]),
    ).toThrow(/hingeFfOverlap/);

    const ok = setFrameHinges(m, ["C1"], [
      { property: "FF_MID", at: 0.1 },
      { property: "FF_MID", at: 0.9 },
    ]);
    expect(ok.model.frames[0].hinges).toHaveLength(2);
  });

  it("refuses mixing fiber-frame and M2/M3 hinges when a direct history damps hinges with initial or member", () => {
    let m = upsertHingeProperty(columnModel(), null, sampleRectProp);
    m = upsertHingeProperty(m, null, {
      id: "MH",
      type: "moment-rotation",
      direction: "M3",
      hysteresis: "kinematic",
      points: [[0.002, 180], [0.02, 200]],
    });

    const withBoth = setFrameHinges(m, ["C1"], [
      { property: "FF1", at: 0.05 },
      { property: "MH", at: 0.95 },
    ]).model;
    expect(frameHasFiberAndMomentHinges(withBoth, withBoth.frames[0].hinges ?? [])).toBe(true);

    const baseHist = {
      id: "TH1",
      type: "direct" as const,
      steps: { count: 10, dt: 0.01 },
      loads: [{ dir: "X" as const, function: "EQ", scale: 1 }],
      damping: { rayleigh: { mass: 0, stiffness: 0.005, hinges: "initial" as const } },
    };
    expect(() => setHistoryCase(withBoth, null, baseHist)).toThrow(/hingeDampFiberAndMoment/);
    expect(() =>
      setHistoryCase(withBoth, null, {
        ...baseHist,
        damping: { rayleigh: { mass: 0, stiffness: 0.005, hinges: "member" } },
      }),
    ).toThrow(/hingeDampFiberAndMoment/);

    const withUndamped = setHistoryCase(withBoth, null, {
      ...baseHist,
      damping: { rayleigh: { mass: 0, stiffness: 0.005, hinges: "undamped" } },
    });
    expect(dampsHingeSegments(withUndamped)).toBe(false);

    const withDampedHist = setHistoryCase(m, null, baseHist);
    expect(dampsHingeSegments(withDampedHist)).toBe(true);
    expect(() =>
      setFrameHinges(withDampedHist, ["C1"], [
        { property: "FF1", at: 0.05 },
        { property: "MH", at: 0.95 },
      ]),
    ).toThrow(/hingeDampFiberAndMoment/);
  });
});

describe("fiber-frame hinge: results tables & Indonesian labels", () => {
  it("shows fiber-frame hinge fiber strains and P/M2/M3 with frame (at) labels", () => {
    let m = upsertHingeProperty(columnModel(), null, sampleRectProp);
    m = setFrameHinges(m, ["C1"], [{ property: "FF1", at: 0.05 }]).model;
    const r: Results = {
      title: "",
      units: m.units,
      notes: [],
      mesh: {
        joints: [],
        frames: [],
        shells: [],
        edge_constraints: [],
        hinge_links: { "~hinge0": ["C1", 0] },
      },
      cases: [
        {
          id: "PUSH",
          displacements: [],
          reactions: [],
          frames: [],
          links: [
            {
              element: "~hinge0",
              nodes: ["1", "2"],
              length: 0,
              axes: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
              stations: [{ x: 0, P: -1000, V2: 50, V3: 0, T: 0, M2: 20, M3: 180, ux: 0, uy: 0, uz: 0 }],
            },
          ],
          fiber_walls: [
            {
              element: "~hinge0",
              axial: -1000,
              moment: 180,
              concrete_compression: -0.0018,
              concrete_tension: 0.0002,
              steel_compression: -0.0015,
              steel_tension: 0.0042,
            },
          ],
        },
      ],
    };
    const U = modelUnits(m);
    expect(hasTable("fiberWalls", m, r)).toBe(true);
    expect(hasTable("linkForces", m, r)).toBe(true);
    const fw = buildTable("fiberWalls", { model: m, results: r, cases: r.cases, heads: r.cases, patterns: null, U });
    expect(fw.rows[0][1]).toBe("C1 (0.05)");
    expect(fw.rows[0][4]).toBeCloseTo(-0.0018, 6);
    const lf = buildTable("linkForces", { model: m, results: r, cases: r.cases, heads: r.cases, patterns: null, U });
    expect(lf.rows[0][1]).toBe("C1 (0.05)");
    expect(lf.rows[0][3]).toBe(-1000);
    expect(lf.rows[0][7]).toBe(20);
    expect(lf.rows[0][8]).toBe(180);
  });

  it("has Indonesian translations for all fiber-frame and damping refusal strings", () => {
    const keys = [
      "df.hlKindFiberFrame",
      "df.hlFfActions",
      "df.hlFfLength",
      "df.hlFfWidthB",
      "df.hlFfDepthH",
      "df.hlFfCover",
      "df.hlFfBarArea",
      "df.hlFfBarsAlong2",
      "df.hlFfBarsAlong3",
      "df.hlFfGrid2",
      "df.hlFfGrid3",
      "df.hlBarsOut",
      "df.hlKind",
      "err.hingeFfLength",
      "err.hingeFfActions",
      "err.hingeFfSection",
      "err.hingeFfExceedsClear",
      "err.hingeFfOverlap",
      "err.hingeDampFiberAndMoment",
      "hc.hingeMember",
    ] as const;
    for (const k of keys) {
      expect(en[k]).toBeTruthy();
      expect(idDict[k]).toBeTruthy();
      expect(idDict[k]).not.toBe(en[k]);
    }
  });
});
