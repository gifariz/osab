import { describe, expect, it } from "vitest";

import { upsertAreaSection } from "./areaOps";
import { bilinearPoints, isConcreteNonlinear, isSteelNonlinear, manderPoints, validateFiberCounts, validateNonlinearPoints, wallSectionsUsingMaterial } from "./materialCurves";
import { deleteMaterial, newModel, upsertMaterial } from "./ops";
import type { AreaSection, Material } from "./types";

// Mander's curve of C30 (30 MPa, E 30,000 MPa) worked out by a separate script (strain, MPa).
const HAND_C30_MPA: [number, number][] = [
  [-0.01199, -0.03],
  [-0.006, -18.0],
  [-0.002, -30.0],
  [-0.0014, -28.1879194631],
  [-0.0008, -20.6896551724],
  [-0.0002, -6.0],
  [0.0, 0.0],
  [0.000113699912, 3.41099735],
  [0.000113699912 + 3.41099735 / 3000.0, 0.0],
];

// The simple steel curve of R400 (400 / 520 MPa) by hand (strain, MPa).
const HAND_R400_MPA: [number, number][] = [
  [-0.0188888888888889, -440.0],
  [-0.002, -400.0],
  [0.0, 0.0],
  [0.002, 400.0],
  [0.0188888888888889, 440.0],
];

// Its compression knots alone (strain, MPa).
const COMPRESSION_KNOTS_MPA: [number, number][] = [
  [-0.01199, -0.03],
  [-0.006, -18.0],
  [-0.002, -30.0],
  [-0.0014, -28.1879194631],
  [-0.0008, -20.6896551724],
  [-0.0002, -6.0],
  [0.0, 0.0],
];

function expectRelClose(actual: number, expected: number, relTol = 1e-9) {
  if (expected === 0) {
    expect(Math.abs(actual)).toBeLessThanOrEqual(1e-12);
  } else {
    expect(Math.abs(actual - expected) / Math.abs(expected)).toBeLessThanOrEqual(relTol);
  }
}

/** Evaluates a piecewise-linear backbone with the solver's linear extension and 0.001 floor on a falling tail. */
function evalBackbone(pts: [number, number][], eps: number): number {
  const n = pts.length;
  if (eps <= pts[0][0]) {
    const slope = (pts[1][1] - pts[0][1]) / (pts[1][0] - pts[0][0]);
    const ext = pts[0][1] + slope * (eps - pts[0][0]);
    if (slope < 0) {
      const peakComp = Math.min(...pts.map((p) => p[1]));
      return Math.min(ext, 0.001 * peakComp);
    }
    return ext;
  }
  if (eps >= pts[n - 1][0]) {
    const slope = (pts[n - 1][1] - pts[n - 2][1]) / (pts[n - 1][0] - pts[n - 2][0]);
    const ext = pts[n - 1][1] + slope * (eps - pts[n - 1][0]);
    if (slope < 0) return Math.max(ext, 0);
    return ext;
  }
  for (let i = 0; i < n - 1; i++) {
    const [e0, s0] = pts[i];
    const [e1, s1] = pts[i + 1];
    if (eps >= e0 && eps <= e1) {
      return s0 + ((s1 - s0) * (eps - e0)) / (e1 - e0);
    }
  }
  return 0;
}

describe("materialCurves", () => {
  it("manderPoints for C30 matches the converter's 8 points and the 9 points worked out by hand", () => {
    // 30 MPa = 30000 kPa, E = 30000 MPa = 30e6 kPa in base model units (kN, m).
    // For C30 both K5 (collinear on K4–K6) and K7 (chord K4–K6 already falls at -0.1*E) are omitted -> 8 points.
    const pts = manderPoints(30_000, 0.002, 30e6, 0.006, -0.1);
    const hand8 = HAND_C30_MPA.slice(1);
    expect(pts).toHaveLength(8);

    for (let i = 0; i < hand8.length; i++) {
      const [eAct, sKpa] = pts[i];
      const [eExp, sMpa] = hand8[i];
      const eTol = i === 6 ? 3e-9 : 1e-9;
      expectRelClose(eAct, eExp, eTol);
      expectRelClose(sKpa / 1000, sMpa, 1e-9);
    }

    // Check every knot of the compression side up to -strain_at_ultimate.
    const compression = COMPRESSION_KNOTS_MPA.slice(1);
    for (let i = 0; i < compression.length; i++) {
      expectRelClose(pts[i][0], compression[i][0], 1e-9);
      expectRelClose(pts[i][1] / 1000, compression[i][1], 1e-9);
    }

    // Sampling both the 8-point C30 curve and the 9-point one at every strain of the latter
    // (and past the 0.001 floor) gives the same curve to 1e-9 relative.
    const hand9Kpa: [number, number][] = HAND_C30_MPA.map(([e, s]) => [e, s * 1000]);
    for (const [eps] of [...HAND_C30_MPA, [-0.015, -0.03] as [number, number]]) {
      const a = evalBackbone(pts, eps);
      const b = evalBackbone(hand9Kpa, eps);
      if (Math.abs(b) < 1e-9) expect(Math.abs(a - b)).toBeLessThan(1e-6);
      else expectRelClose(a, b, 1e-9);
    }
    expect(validateNonlinearPoints(pts)).toBe(true);
  });

  it("manderPoints matches four concretes worked out by hand to 1e-6 MPa in stress and 1e-9 in strain", () => {
    // The knots by Mander's formula, worked out by a separate script (strain, MPa).
    const concretes: {
      name: string;
      fcMpa: number;
      eMpa: number;
      e0: number;
      eu: number;
      finalSlope: number;
      expectedMpa: [number, number][];
    }[] = [
      {
        name: "p1_fc28_e26",
        fcMpa: 28,
        eMpa: 26_000,
        e0: 0.002,
        eu: 0.006,
        finalSlope: -0.1,
        expectedMpa: [
          [-0.0118346938, -0.028],
          [-0.006, -15.19820387],
          [-0.004, -21.45019263],
          [-0.002, -28.0],
          [-0.0014051282, -26.11560767],
          [-0.0008102564, -18.7925038],
          [-0.0002153846, -5.6],
          [0, 0],
          [0.0001267437, 3.29533651],
          [0.0013941808, 0],
        ],
      },
      {
        name: "p2_c30_u005_s02",
        fcMpa: 30,
        eMpa: 30_000,
        e0: 0.002,
        eu: 0.005,
        finalSlope: -0.2,
        expectedMpa: [
          [-0.0084432759, -0.03],
          [-0.005, -20.68965517],
          [-0.0035, -25.84615385],
          [-0.002, -30.0],
          [-0.0014, -28.18791946],
          [-0.0008, -20.68965517],
          [-0.0002, -6.0],
          [0, 0],
          [0.0001136999, 3.41099735],
          [0.001250699, 0],
        ],
      },
      {
        name: "p3_fc28_e32",
        fcMpa: 28,
        eMpa: 32_000,
        e0: 0.002,
        eu: 0.006,
        finalSlope: -0.1,
        expectedMpa: [
          [-0.011952598, -0.028],
          [-0.006, -19.07631355],
          [-0.004, -23.66564873],
          [-0.002, -28.0],
          [-0.0013916667, -26.59076527],
          [-0.0007833333, -20.16776756],
          [-0.000175, -5.6],
          [0, 0],
          [0.0001029793, 3.29533651],
          [0.0011327719, 0],
        ],
      },
      {
        name: "p4_fc35_e25_e0025_u008_s015",
        fcMpa: 35,
        eMpa: 25_000,
        e0: 0.0025,
        eu: 0.008,
        finalSlope: -0.15,
        expectedMpa: [
          [-0.0124169451, -0.035],
          [-0.008, -16.59854411],
          [-0.00525, -25.03766051],
          [-0.0025, -35.0],
          [-0.00176, -32.49952285],
          [-0.00102, -23.13084793],
          [-0.00028, -7.0],
          [0, 0],
          [0.0001473719, 3.68429823],
          [0.0016210912, 0],
        ],
      },
    ];

    for (const p of concretes) {
      const pts = manderPoints(p.fcMpa * 1000, p.e0, p.eMpa * 1000, p.eu, p.finalSlope);
      expect(pts, p.name).toHaveLength(p.expectedMpa.length);
      for (let i = 0; i < p.expectedMpa.length; i++) {
        const [eAct, sKpa] = pts[i];
        const [eExp, sMpa] = p.expectedMpa[i];
        // Table prints strain to 10 decimals (5e-11 rounding) and stress to 8 decimals (5e-9 MPa).
        expect(Math.abs(eAct - eExp), `${p.name}[${i}] strain`).toBeLessThanOrEqual(1e-9);
        expect(Math.abs(sKpa / 1000 - sMpa), `${p.name}[${i}] stress`).toBeLessThanOrEqual(1e-6);
      }
      expect(validateNonlinearPoints(pts), p.name).toBe(true);
    }
  });

  it("manderPoints refuses E <= f'c / strainAtFc and succeeds just above it", () => {
    const fc = 30_000; // 30 MPa in kPa
    const e0 = 0.002;
    const eSec = fc / e0; // 15_000_000 kPa = 15000 MPa
    expect(() => manderPoints(fc, e0, eSec - 1)).toThrow(/E must be above/);
    expect(() => manderPoints(fc, e0, eSec)).toThrow(/E must be above/);
    const pts = manderPoints(fc, e0, eSec + 1000);
    expect(validateNonlinearPoints(pts)).toBe(true);
    expect(pts.find(([e]) => e === -e0)?.[1]).toBeCloseTo(-fc, 6);
  });

  it("bilinearPoints for R400 matches the curve by hand to 1e-9 relative", () => {
    // Fy = 400 MPa, Fu = 520 MPa, E = 200000 MPa in base units (kN, m).
    const pts = bilinearPoints(400_000, 520_000, 200_000_000);
    expect(pts).toHaveLength(HAND_R400_MPA.length);

    for (let i = 0; i < HAND_R400_MPA.length; i++) {
      expectRelClose(pts[i][0], HAND_R400_MPA[i][0], 1e-9);
      expectRelClose(pts[i][1] / 1000, HAND_R400_MPA[i][1], 1e-9);
    }
    expect(validateNonlinearPoints(pts)).toBe(true);
  });

  it("validates nonlinear stress-strain point rules", () => {
    expect(
      validateNonlinearPoints([
        [-0.002, -400_000],
        [0, 0],
        [0.002, 400_000],
      ]),
    ).toBe(true);
    // Zero stress allowed on either side (e.g. concrete tension softening to 0).
    expect(
      validateNonlinearPoints([
        [-0.002, -30_000],
        [0, 0],
        [0.0001, 3_000],
        [0.001, 0],
      ]),
    ).toBe(true);
    // Non-increasing strains
    expect(
      validateNonlinearPoints([
        [-0.002, -400_000],
        [-0.002, -400_000],
        [0, 0],
        [0.002, 400_000],
      ]),
    ).toBe(false);
    // Missing (0, 0)
    expect(
      validateNonlinearPoints([
        [-0.002, -400_000],
        [0.002, 400_000],
      ]),
    ).toBe(false);
    // Nonzero stress at strain 0
    expect(
      validateNonlinearPoints([
        [-0.002, -400_000],
        [0, 10],
        [0.002, 400_000],
      ]),
    ).toBe(false);
    // Only one side
    expect(
      validateNonlinearPoints([
        [0, 0],
        [0.001, 200_000],
        [0.002, 400_000],
      ]),
    ).toBe(false);
    // Wrong stress sign
    expect(
      validateNonlinearPoints([
        [-0.002, 400_000],
        [0, 0],
        [0.002, 400_000],
      ]),
    ).toBe(false);
    expect(
      validateNonlinearPoints([
        [-0.002, -400_000],
        [0, 0],
        [0.002, -400_000],
      ]),
    ).toBe(false);
    // Non-finite
    expect(
      validateNonlinearPoints([
        [-0.002, Number.NaN],
        [0, 0],
        [0.002, 400_000],
      ]),
    ).toBe(false);
  });

  it("validates fiber counts against the solver range", () => {
    expect(validateFiberCounts(7, 6)).toBe(true);
    expect(validateFiberCounts(1, 2)).toBe(true);
    expect(validateFiberCounts(2, 1)).toBe(true);
    expect(validateFiberCounts(1, 1)).toBe(false);
    expect(validateFiberCounts(0, 6)).toBe(false);
    expect(validateFiberCounts(7, 0)).toBe(false);
    expect(validateFiberCounts(2.5, 6)).toBe(false);
  });

  it("filters concrete and steel nonlinear materials", () => {
    const c30: Material = { id: "C30", type: "concrete", E: 30e6, nu: 0.2, fc: 30_000, nonlinear: { points: manderPoints(30_000), hysteresis: "concrete" } };
    const r400: Material = { id: "R400", type: "steel", E: 200e6, nu: 0.3, fy: 400_000, fu: 520_000, nonlinear: { points: bilinearPoints(400_000, 520_000), hysteresis: "kinematic" } };
    const plain: Material = { id: "Plain", type: "concrete", E: 30e6, nu: 0.2 };
    expect(isConcreteNonlinear(c30)).toBe(true);
    expect(isSteelNonlinear(c30)).toBe(false);
    expect(isConcreteNonlinear(r400)).toBe(false);
    expect(isSteelNonlinear(r400)).toBe(true);
    expect(isConcreteNonlinear(plain)).toBe(false);
    expect(isSteelNonlinear(plain)).toBe(false);
  });
});

describe("lossless form/op saves for materials and area sections", () => {
  it("upsertMaterial keeps unshown/unknown fields and updates wall_reinforcement on rename", () => {
    let m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
    const c30: Material & { future_tag?: string } = {
      id: "C30",
      type: "concrete",
      E: 30e6,
      nu: 0.2,
      fc: 30_000,
      nonlinear: { points: manderPoints(30_000), hysteresis: "concrete", energy_factor: 0.5 },
      future_tag: "keep-me",
    };
    const r400: Material = {
      id: "R400",
      type: "steel",
      E: 200e6,
      nu: 0.3,
      fy: 400_000,
      fu: 520_000,
      nonlinear: { points: bilinearPoints(400_000, 520_000), hysteresis: "kinematic" },
    };
    m = upsertMaterial(m, null, c30);
    m = upsertMaterial(m, null, r400);
    const wallSec: AreaSection = {
      id: "W300",
      type: "shell-thin",
      property_type: "wall",
      material: "C30",
      thickness: 0.3,
      wall_reinforcement: { vertical: 0.005, concrete: "C30", steel: "R400", fibers: { concrete: 7, steel: 6 }, bars_out_of_concrete: true },
    };
    m = upsertAreaSection(m, null, wallSec);

    // Deleting a material referenced by wall_reinforcement is blocked.
    expect(() => deleteMaterial(m, "R400")).toThrow();
    expect(wallSectionsUsingMaterial(m, "C30")).toEqual(["W300"]);
    expect(wallSectionsUsingMaterial(m, "R400")).toEqual(["W300"]);

    // Updating a material preserves unknown fields and nonlinear curve, and propagates renames.
    const updated = { ...m.materials.find((x) => x.id === "C30")!, id: "C30_NEW", E: 31e6 };
    m = upsertMaterial(m, "C30", updated);
    const saved = m.materials.find((x) => x.id === "C30_NEW") as (Material & { future_tag?: string }) | undefined;
    expect(saved?.E).toBe(31e6);
    expect(saved?.future_tag).toBe("keep-me");
    expect(saved?.nonlinear?.hysteresis).toBe("concrete");
    expect(saved?.nonlinear?.energy_factor).toBe(0.5);
    expect(m.area_sections.find((s) => s.id === "W300")?.wall_reinforcement?.concrete).toBe("C30_NEW");
  });

  it("upsertAreaSection keeps unshown/unknown fields and preserves areas[].wall_reinforcement", () => {
    let m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
    const wallSec: AreaSection & { extra_flag?: number } = {
      id: "W300",
      type: "shell-thin",
      property_type: "wall",
      material: m.materials[0].id,
      thickness: 0.3,
      wall_reinforcement: { vertical: 0.005, concrete: "C30", steel: "R400", fibers: { concrete: 7, steel: 6 }, bars_out_of_concrete: true },
      extra_flag: 42,
    };
    m = upsertAreaSection(m, null, wallSec);
    m = {
      ...m,
      areas: [
        {
          id: "A1",
          nodes: ["1", "2", "3", "4"],
          section: "W300",
          wall_reinforcement: { vertical: 0.01 },
        },
      ],
    };

    const edited = { ...m.area_sections.find((s) => s.id === "W300")!, thickness: 0.35 };
    m = upsertAreaSection(m, "W300", edited);
    const saved = m.area_sections.find((s) => s.id === "W300") as (AreaSection & { extra_flag?: number }) | undefined;
    expect(saved?.thickness).toBe(0.35);
    expect(saved?.extra_flag).toBe(42);
    expect(saved?.wall_reinforcement?.vertical).toBe(0.005);
    expect(m.areas[0].wall_reinforcement?.vertical).toBe(0.01);
  });
});
