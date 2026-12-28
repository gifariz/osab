// The time lists in the app (the format: solver/src/model/history.rs and
// solver/tests/time_format.rs): read and written back as the file gives them, format 3 only when used, a model
// without them as before, and a file in other units converted (an acceleration factor takes the length factor,
// also where the file leaves it out; functions, periods and pattern factors have no unit).

import { describe, expect, it } from "vitest";

import { fileFormat, normalizeModel } from "../model/ops";
import { usesTime } from "../model/timeHistory";

/** The solver's test model's time fields (solver/tests/time_format.rs). */
const TIME = {
  time_functions: [
    { id: "H1", dt: 0.01, values: [0.0, 0.1, -0.2] },
    { id: "H2", points: [[0.0, 0.0], [0.5, 1.0], [0.5, 0.5], [1.0, 0.0]] },
    { id: "H3", file: "records/H3.txt", skip: 4, columns: "values", dt: 0.01 },
  ],
  ground_motions: [{ id: "GM1", h1: "H1", h2: "H3", unit: 9.80665, scale: 1.83 }],
  record_sets: [{ id: "SET", motions: ["GM1"], target: { function: "MCE", scale: 9.80665 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.4, 7.2], ratio: 0.9, mean: "M" }],
  history_cases: [
    { id: "TH1", type: "modal", loads: [{ motion: "GM1", angle: 30.0 }], steps: { count: 100, dt: 0.01 } },
    {
      id: "TH2",
      type: "modal",
      modal: "Modal",
      loads: [
        { dir: "X", function: "H2", scale: 9.80665, arrival: 0.2, time_factor: 1.5 },
        { pattern: "PUSH", function: "H1" },
      ],
      steps: { count: 50, dt: 0.02 },
      start: "periodic",
      damping: { modal: { proportional: { periods: [0.24, 1.8], ratios: [0.065, 0.03] }, overrides: [{ mode: 2, ratio: 0.12 }] } },
      output: { snapshots: { at_peak_of: ["roof"], times: [0.5] } },
    },
  ],
  buckling_cases: [{ id: "BK", loads: [{ pattern: "DEAD", scale: 1.0 }], modes: 6, stiffness_from: "G" }],
};

const raw = (time: object = {}, combos: object[] = []) => ({
  units: { force: "kN", length: "m" },
  nodes: [{ id: "1" }, { id: "2", z: 3 }],
  load_patterns: [{ id: "DEAD", type: "dead" }, { id: "PUSH" }],
  load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }],
  modal: { id: "Modal", modes: 2 },
  load_combinations: combos,
  ...time,
});

describe("the time lists are read and written as given", () => {
  it("keeps every field of every list, and the mean's rule, in format 3", () => {
    const mean = { id: "M", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }, { case: "TH2", scale: 1 }] };
    const m = normalizeModel(raw(TIME, [mean]));
    for (const [k, v] of Object.entries(TIME)) expect(JSON.parse(JSON.stringify(m[k as keyof typeof m])), k).toEqual(v);
    expect(m.load_combinations[0]).toEqual(mean);
    expect(fileFormat(m)).toBe(3);
    const again = normalizeModel(JSON.parse(JSON.stringify(m)));
    expect(JSON.stringify(again)).toBe(JSON.stringify(m));
  });

  it("keeps a field the solver refuses, so the run names it", () => {
    const m = normalizeModel(raw({ history_cases: [{ ...TIME.history_cases[0], integration: "newmark" }] }));
    expect((m.history_cases![0] as unknown as { integration: string }).integration).toBe("newmark");
  });

  it("a model without them is as before; any one list, or a mean, needs format 3", () => {
    const plain = normalizeModel(raw());
    for (const k of Object.keys(TIME)) expect(k in plain, k).toBe(false);
    expect(usesTime(plain)).toBe(false);
    expect(JSON.stringify(normalizeModel(raw({ time_functions: [], history_cases: [] })))).toBe(JSON.stringify(plain));
    for (const [k, v] of Object.entries(TIME)) expect(usesTime(normalizeModel(raw({ [k]: v }))), k).toBe(true);
    expect(usesTime(normalizeModel(raw({}, [{ id: "M", type: "mean", of: "extremes", items: [] }])))).toBe(true);
  });

  it("names given as numbers are read as text", () => {
    const m = normalizeModel(raw({ time_functions: [{ id: 7, dt: 0.1, values: [0] }], ground_motions: [{ id: 1, h1: 7 }], history_cases: [{ id: 3, type: "modal", loads: [{ pattern: "PUSH", function: 7 }], steps: { count: 1, dt: 0.1 } }] }));
    expect(m.time_functions![0].id).toBe("7");
    expect(m.ground_motions![0]).toEqual({ id: "1", h1: "7" });
    expect(m.history_cases![0].loads[0].function).toBe("7");
  });
});

describe("a file in other units", () => {
  it("converts the acceleration factors by the length factor, also where they are left out", () => {
    const mm = {
      ...raw({
        time_functions: [{ id: "H1", dt: 0.01, values: [0.0, 0.1, -0.2] }],
        ground_motions: [{ id: "GM1", h1: "H1", unit: 9806.65 }, { id: "GM2", h1: "H1" }],
        record_sets: [{ id: "SET", motions: ["GM1"], target: { function: "MCE", scale: 9806.65 }, periods: [0.4, 7.2] }],
        history_cases: [
          {
            id: "TH",
            type: "modal",
            loads: [{ dir: "X", function: "H1", scale: 9806.65 }, { dir: "Y", function: "H1" }, { pattern: "PUSH", function: "H1", scale: 2 }, { motion: "GM1", scale: 1.5 }],
            steps: { count: 10, dt: 0.01 },
            damping: { modal: { proportional: { mass: 0.3, stiffness: 0.002 } } },
          },
        ],
      }),
      units: { force: "N", length: "mm" },
    };
    const m = normalizeModel(mm);
    expect(m.time_functions![0].values).toEqual([0.0, 0.1, -0.2]);
    expect(m.ground_motions![0].unit).toBeCloseTo(9.80665, 12);
    expect(m.ground_motions![1].unit).toBeCloseTo(0.001, 15);
    expect(m.record_sets![0].target.scale).toBeCloseTo(9.80665, 12);
    expect(m.record_sets![0].periods).toEqual([0.4, 7.2]);
    const loads = m.history_cases![0].loads;
    expect(loads[0].scale).toBeCloseTo(9.80665, 12);
    expect(loads[1].scale).toBeCloseTo(0.001, 15);
    expect(loads[2].scale).toBe(2);
    expect(loads[3].scale).toBe(1.5);
    expect(m.history_cases![0].steps).toEqual({ count: 10, dt: 0.01 });
    expect(m.history_cases![0].damping).toEqual({ modal: { proportional: { mass: 0.3, stiffness: 0.002 } } });
  });
});
