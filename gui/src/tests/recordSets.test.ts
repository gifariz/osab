// Ground motions, record sets and the mean in the app (the format and checks:
// solver/src/check/history.rs): the named commands with the solver's checks, renames followed and
// deletions refused while named, a mean's rule required, a record set's combinations made for the user, and the
// period range proposed from the modal results.

import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { EditError, normalizeModel } from "../model/ops";
import { proposedPeriods } from "../model/timeHistory";
import { deleteSpectrumFunction, setSpectrumFunction } from "../model/spectrum";
import type { GroundMotion, LoadCombination, Model, RecordSet } from "../model/types";

const base = (): Model =>
  normalizeModel({
    load_patterns: [{ id: "DEAD", type: "dead" }],
    load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }] }],
    modal: { id: "Modal", modes: 3 },
    spectrum_functions: [{ id: "MCE", points: [[0, 1], [10, 1]] }],
    time_functions: [
      { id: "A1", dt: 0.01, values: [0, 1, 0] },
      { id: "A2", dt: 0.01, values: [0, -1, 0] },
      { id: "B1", dt: 0.01, values: [0, 2, 0] },
    ],
    ground_motions: [{ id: "GM1", h1: "A1", h2: "A2", unit: 9.80665 }, { id: "GM2", h1: "B1" }],
    history_cases: [
      { id: "TH1", type: "modal", loads: [{ motion: "GM1" }], steps: { count: 2, dt: 0.01 } },
      { id: "TH2", type: "modal", loads: [{ motion: "GM2" }], steps: { count: 2, dt: 0.01 } },
    ],
  });

const SET: RecordSet = { id: "MCE-SET", motions: ["GM1", "GM2"], target: { function: "MCE", scale: 9.80665 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.4, 7.2], ratio: 0.9 };

const refused = (f: () => unknown, key: string) => {
  let e: unknown;
  try {
    f();
  } catch (x) {
    e = x;
  }
  expect(e, key).toBeInstanceOf(EditError);
  expect((e as EditError).key).toBe(key);
  expect(editErrorText(e as EditError, "en")).not.toMatch(/err\./);
  expect(editErrorText(e as EditError, "id")).not.toMatch(/err\./);
};

describe("ground motions", () => {
  it("one or two components, the unit and factor written only when not 1; renames follow; in use, kept", () => {
    let m = applyCommand(base(), "groundMotion.set", { oldId: null, motion: { id: "GM3", h1: "B1", unit: 1, scale: 1.83 } });
    expect(m.ground_motions![2]).toEqual({ id: "GM3", h1: "B1", scale: 1.83 });
    m = applyCommand(m, "recordSet.set", { oldId: null, set: SET });
    m = applyCommand(m, "groundMotion.set", { oldId: "GM1", motion: { id: "RSN1", h1: "A1", h2: "A2", unit: 9.80665 } });
    expect(m.history_cases![0].loads[0].motion).toBe("RSN1");
    expect(m.record_sets![0].motions).toEqual(["RSN1", "GM2"]);
    refused(() => applyCommand(m, "groundMotion.delete", { id: "RSN1" }), "err.motionInUse");
    refused(() => applyCommand(m, "timeFunction.delete", { id: "A2" }), "err.timeFunctionInUse");
    m = applyCommand(m, "groundMotion.delete", { id: "GM3" });
    expect(m.ground_motions!.map((g) => g.id)).toEqual(["RSN1", "GM2"]);
  });

  it("refuses what the solver refuses", () => {
    const set = (motion: object) => () => applyCommand(base(), "groundMotion.set", { oldId: null, motion: motion as GroundMotion });
    refused(set({ id: "GM1", h1: "A1" }), "err.nameExists");
    refused(set({ id: "X", h1: "NOPE" }), "err.unknownTimeFunction");
    refused(set({ id: "X", h1: "A1", h2: "NOPE" }), "err.unknownTimeFunction");
    refused(set({ id: "X", h1: "A1", unit: 0 }), "err.motionUnit");
    refused(set({ id: "X", h1: "A1", scale: NaN }), "err.motionScale");
  });
});

describe("record sets", () => {
  it("are written with every field; renames of the target function and of the mean follow", () => {
    let m = applyCommand(base(), "recordSet.set", { oldId: null, set: SET });
    expect(m.record_sets).toEqual([SET]);
    m = setSpectrumFunction(m, "MCE", { id: "MCE-R", points: [[0, 1], [10, 1]] });
    expect(m.record_sets![0].target.function).toBe("MCE-R");
    refused(() => deleteSpectrumFunction(m, "MCE-R"), "err.functionInCase");
  });

  it("refuses what the solver refuses", () => {
    const set = (patch: Partial<RecordSet>) => () => applyCommand(base(), "recordSet.set", { oldId: null, set: { ...SET, ...patch } });
    refused(set({ motions: [] }), "err.setNoMotions");
    refused(set({ motions: ["GM9"] }), "err.unknownMotion");
    refused(set({ target: { function: "NONE", scale: 1 } }), "err.unknownFunction");
    refused(set({ damping: -0.01 }), "err.setNumbers");
    refused(set({ periods: [2, 1] }), "err.setPeriods");
    refused(set({ periods: [0, 1] }), "err.setPeriods");
    refused(set({ ratio: 0 }), "err.setRatio");
    refused(set({ mean: "G" }), "err.setMean");
  });

  it("makes its combinations: gravity plus each record, then their mean with the rule asked; made again, replaced", () => {
    let m = applyCommand(base(), "recordSet.set", { oldId: null, set: SET });
    m = applyCommand(m, "recordSet.makeCombinations", { set: "MCE-SET", gravity: "G", cases: ["TH1", "TH2"], mean: "MCE-mean", of: "peaks" });
    expect(m.load_combinations).toEqual([
      { id: "MCE-SET-TH1", type: "linear-add", items: [{ case: "G", scale: 1 }, { case: "TH1", scale: 1 }] },
      { id: "MCE-SET-TH2", type: "linear-add", items: [{ case: "G", scale: 1 }, { case: "TH2", scale: 1 }] },
      { id: "MCE-mean", type: "mean", of: "peaks", items: [{ combo: "MCE-SET-TH1", scale: 1 }, { combo: "MCE-SET-TH2", scale: 1 }] },
    ]);
    expect(m.record_sets![0].mean).toBe("MCE-mean");
    // The mean cannot be deleted while the set names it; renamed, the set follows.
    refused(() => applyCommand(m, "combination.delete", { id: "MCE-mean" }), "err.comboInCombo");
    // Made again without gravity, with the other rule: the old ones replaced, the parts the cases themselves.
    m = applyCommand(m, "recordSet.makeCombinations", { set: "MCE-SET", gravity: null, cases: ["TH1", "TH2"], mean: "MCE-mean", of: "extremes" });
    expect(m.load_combinations.find((c) => c.id === "MCE-mean")).toEqual({ id: "MCE-mean", type: "mean", of: "extremes", items: [{ case: "TH1", scale: 1 }, { case: "TH2", scale: 1 }] });
    refused(() => applyCommand(m, "recordSet.makeCombinations", { set: "MCE-SET", gravity: null, cases: [], mean: "M", of: "peaks" }), "err.setNoCases");
    refused(() => applyCommand(m, "recordSet.makeCombinations", { set: "MCE-SET", gravity: null, cases: ["TH1"], mean: "M", of: "average" as never }), "err.commandArgs");
  });
});

describe("the mean's rule", () => {
  it("is required for a mean and refused for any other combination", () => {
    const set = (combination: object) => () => applyCommand(base(), "combination.set", { oldId: null, combination: combination as LoadCombination });
    refused(set({ id: "M", type: "mean", items: [{ case: "TH1", scale: 1 }] }), "err.meanOf");
    refused(set({ id: "M", type: "linear-add", of: "peaks", items: [{ case: "G", scale: 1 }] }), "err.ofOnlyMean");
    const m = set({ id: "M", type: "mean", of: "extremes", items: [{ case: "TH1", scale: 1 }, { case: "TH2", scale: 1 }] })();
    expect(m.load_combinations[0].of).toBe("extremes");
  });
});

describe("the period range proposed", () => {
  it("is 0.2 times the smaller and 2.0 times the larger first-mode period in X and Y", () => {
    const modes = [
      { period: 1.2, mass_ratio: [0.7, 0.01, 0, 0, 0, 0] },
      { period: 1.0, mass_ratio: [0.02, 0.68, 0, 0, 0, 0] },
      { period: 0.4, mass_ratio: [0.1, 0.1, 0, 0, 0, 0] },
    ];
    const p = proposedPeriods(modes)!;
    expect(p.tx).toBe(1.2);
    expect(p.ty).toBe(1.0);
    expect(p.range[0]).toBeCloseTo(0.2, 12);
    expect(p.range[1]).toBeCloseTo(2.4, 12);
    expect(proposedPeriods(undefined)).toBeNull();
  });
});
