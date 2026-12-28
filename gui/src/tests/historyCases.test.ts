// History and buckling cases in the app (the format and its checks:
// solver/src/check/history.rs, solver/tests/time_format.rs): the named commands keep a case as the solver writes it,
// refuse what the solver refuses, follow renames of what they name and keep what they name from being deleted; the
// output grid's two warnings and the records' grid.

import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { caseStatus } from "../model/caseStatus";
import { checkHistoryCase, EditError, namableHistories, normalizeModel } from "../model/ops";
import { gridWarnings, hasFrameHinges, proposedGrid, showHingeDamping, stripDirectOnlyFields, stripModalOnlyFields } from "../model/timeHistory";
import type { BucklingCase, HistoryCase, Model, Results } from "../model/types";

const base = (): Model =>
  normalizeModel({
    nodes: [{ id: "1" }, { id: "2", z: 3 }],
    load_patterns: [{ id: "DEAD", type: "dead" }, { id: "PUSH" }],
    load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }],
    modal: { id: "Modal", modes: 2 },
    monitors: [{ id: "roof", joint: "2", dof: "UX" }],
    time_functions: [
      { id: "H1", dt: 0.01, values: [0, 0.1, -0.2, 0.1, 0] },
      { id: "H2", points: [[0, 0], [0.5, 1], [0.5, 0.5], [1, 0]] },
    ],
    ground_motions: [{ id: "GM1", h1: "H1", h2: "H2", unit: 9.80665 }],
  });

/** The solver's test case TH2, every field. */
const TH2: HistoryCase = {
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
};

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

const add = (m: Model, historyCase: HistoryCase) => applyCommand(m, "historyCase.set", { oldId: null, historyCase });

describe("history cases through named commands", () => {
  it("keeps a case as the solver writes it: every field given, the loads' defaults left out", () => {
    const m = add(base(), TH2);
    expect(m.history_cases).toEqual([TH2]);
    const plain = add(m, { id: "TH1", type: "modal", loads: [{ motion: "GM1", scale: 1, angle: 30, arrival: 0, time_factor: 1 }], steps: { count: 100, dt: 0.01 }, damping: { modal: { ratio: 0.05 } } });
    expect(plain.history_cases![1]).toEqual({ id: "TH1", type: "modal", loads: [{ motion: "GM1", angle: 30 }], steps: { count: 100, dt: 0.01 }, damping: { modal: { ratio: 0.05 } } });
  });

  it("refuses what the solver refuses", () => {
    const m = base();
    const set = (patch: Partial<HistoryCase>) => () => add(m, { ...TH2, ...patch });
    refused(set({ id: "G" }), "err.nameExists");
    refused(set({ id: "Modal" }), "err.modalName");
    refused(set({ modal: "Nope" }), "err.unknownModal");
    refused(() => add(normalizeModel({ ...base(), modal: undefined }), { ...TH2, modal: undefined }), "err.hcNoModal");
    refused(set({ loads: [] }), "err.hcNoLoads");
    refused(set({ loads: [{ motion: "GM1", dir: "X", function: "H1" }] }), "err.hcLoadKind");
    refused(set({ loads: [{ motion: "GM9" }] }), "err.hcUnknownMotion");
    refused(set({ loads: [{ motion: "GM1", function: "H1" }] }), "err.hcMotionFunction");
    refused(set({ loads: [{ dir: "X" }] }), "err.hcNeedsFunction");
    refused(set({ loads: [{ dir: "X", function: "H9" }] }), "err.unknownTimeFunction");
    refused(set({ loads: [{ pattern: "NONE", function: "H1" }] }), "err.unknownPattern");
    refused(set({ loads: [{ dir: "X", function: "H1", scale: NaN }] }), "err.hcLoadNumbers");
    refused(set({ loads: [{ dir: "X", function: "H1", time_factor: 0 }] }), "err.hcTimeFactor");
    refused(set({ steps: { count: 0, dt: 0.01 } }), "err.hcSteps");
    refused(set({ steps: { count: 10, dt: 0 } }), "err.hcSteps");
    refused(set({ damping: { modal: { ratio: 0.05, by_period: [[1, 0.02]] } } }), "err.hcDampingForm");
    refused(set({ damping: { modal: {} } }), "err.hcDampingForm");
    refused(set({ damping: { modal: { ratio: -0.01 } } }), "err.hcDampingRatio");
    refused(set({ damping: { modal: { by_period: [[1, 0.02], [0.5, 0.03]] } } }), "err.hcDampingTable");
    refused(set({ damping: { modal: { proportional: { mass: 0.1, periods: [1, 2], ratios: [0.05, 0.05] } } } }), "err.hcProportional");
    refused(set({ damping: { modal: { proportional: { periods: [1, 1], ratios: [0.05, 0.05] } } } }), "err.hcProportional");
    refused(set({ damping: { modal: { ratio: 0.05, overrides: [{ mode: 0, ratio: 0.1 }] } } }), "err.hcOverride");
    refused(set({ output: { snapshots: { at_peak_of: ["nope"] } } }), "err.hcSnapshotMonitor");
    refused(set({ output: { snapshots: { times: [-1] } } }), "err.hcSnapshotTimes");
  });

  it("follows renames of what it names, and keeps it from being deleted", () => {
    let m = add(base(), TH2);
    m = applyCommand(m, "loadPattern.set", { oldId: "PUSH", pattern: { id: "LAT", type: "other" } });
    expect(m.history_cases![0].loads[1].pattern).toBe("LAT");
    m = applyCommand(m, "timeFunction.set", { oldId: "H2", fn: { id: "RAMP", points: [[0, 0], [1, 1]] } });
    expect(m.history_cases![0].loads[0].function).toBe("RAMP");
    m = applyCommand(m, "monitor.set", { oldId: "roof", monitor: { id: "top", joint: "2", dof: "UX" } });
    expect(m.history_cases![0].output!.snapshots!.at_peak_of).toEqual(["top"]);
    m = applyCommand(m, "modalCase.set", { oldId: "Modal", modalCase: { id: "Modes", modes: 2 } });
    expect(m.history_cases![0].modal).toBe("Modes");
    refused(() => applyCommand(m, "loadPattern.delete", { id: "LAT" }), "err.patternInCase");
    refused(() => applyCommand(m, "timeFunction.delete", { id: "RAMP" }), "err.timeFunctionInUse");
    refused(() => applyCommand(m, "monitor.delete", { id: "top" }), "err.monitorInUse");
    refused(() => applyCommand(m, "modalCase.delete", { id: "Modes" }), "err.modalInUse");
    // A combination may name it (a mean); then it is renamed in it and cannot be deleted.
    m = applyCommand(m, "combination.set", { oldId: null, combination: { id: "M", type: "mean", of: "peaks", items: [{ case: "TH2", scale: 1 }] } });
    m = applyCommand(m, "historyCase.set", { oldId: "TH2", historyCase: { ...m.history_cases![0], id: "TH-2" } });
    expect(m.load_combinations[0].items[0].case).toBe("TH-2");
    refused(() => applyCommand(m, "historyCase.delete", { id: "TH-2" }), "err.caseInCombo");
    m = applyCommand(m, "combination.delete", { id: "M" });
    m = applyCommand(m, "historyCase.delete", { id: "TH-2" });
    expect("history_cases" in m).toBe(false);
  });

  it("its name is a case name: a load case cannot take it", () => {
    const m = add(base(), TH2);
    refused(() => applyCommand(m, "loadCase.set", { oldId: null, loadCase: { id: "TH2", loads: [{ pattern: "DEAD", scale: 1 }] } }), "err.nameExists");
  });
});

describe("the output grid", () => {
  const m = base();
  // H1: 4 steps of 0.01 s; H2: points 0.5 s apart, to 1 s.
  it("proposes the records' smallest step and their length on the case's time", () => {
    expect(proposedGrid(m, [{ motion: "GM1" }])).toEqual({ dt: 0.01, count: 100 });
    expect(proposedGrid(m, [{ dir: "X", function: "H1", time_factor: 2, arrival: 1 }])).toEqual({ dt: 0.02, count: 54 });
    expect(proposedGrid(m, [{ pattern: "PUSH", function: "NONE" }])).toBeNull();
  });

  it("warns of a step longer than a record's, and of a case shorter than its records", () => {
    expect(gridWarnings(m, { loads: [{ motion: "GM1" }], steps: { count: 100, dt: 0.01 } })).toEqual({});
    expect(gridWarnings(m, { loads: [{ motion: "GM1" }], steps: { count: 50, dt: 0.02 } })).toEqual({ coarse: { step: 0.01 } });
    expect(gridWarnings(m, { loads: [{ motion: "GM1" }], steps: { count: 50, dt: 0.01 } })).toEqual({ short: { end: 1 } });
  });
});

describe("buckling cases", () => {
  const set = (b: BucklingCase, m = base()) => applyCommand(m, "bucklingCase.set", { oldId: null, bucklingCase: b });

  it("keeps a case with its loads, modes and start stiffness; renames of its nonlinear case follow", () => {
    let m = set({ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], modes: 4, stiffness_from: "G" });
    expect(m.buckling_cases).toEqual([{ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], modes: 4, stiffness_from: "G" }]);
    m = applyCommand(m, "loadCase.set", { oldId: "G", loadCase: { id: "G2", loads: [{ pattern: "DEAD", scale: 1 }] } });
    expect(m.buckling_cases![0].stiffness_from).toBe("G2");
    refused(() => applyCommand(m, "loadCase.delete", { id: "G2" }), "err.caseInCase");
    m = applyCommand(m, "bucklingCase.delete", { id: "BK" });
    expect("buckling_cases" in m).toBe(false);
  });

  it("refuses what the solver refuses", () => {
    refused(() => set({ id: "BK", loads: [] }), "err.bkNoLoads");
    refused(() => set({ id: "BK", loads: [{ pattern: "X", scale: 1 }] }), "err.unknownPattern");
    refused(() => set({ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], modes: 0 }), "err.modes");
    refused(() => set({ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], stiffness_from: "G", stiffness: "unstressed" }), "err.modalStiffness");
    refused(() => set({ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], stiffness_from: "nope" }), "err.bucklingStiffnessFrom");
    refused(() => set({ id: "G", loads: [{ pattern: "DEAD", scale: 1 }] }), "err.nameExists");
  });
});

describe("direct-integration history cases", () => {
  const directBase = (): Model =>
    normalizeModel({
      ...base(),
      mass_sources: [
        { id: "MS1", elements: true },
        { id: "MS2", elements: false, joint_masses: true },
      ],
      modal_cases: [
        { id: "Modal1", modes: 2, mass_source: "MS1" },
        { id: "Modal2", modes: 2, mass_source: "MS2" },
      ],
      modal: undefined,
      load_cases: [
        { id: "LIN", loads: [{ pattern: "DEAD", scale: 1 }] },
        { id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
      ],
    });

  const DIRECT: HistoryCase = {
    id: "DH1",
    type: "direct",
    nonlinear: true,
    continue_from: "G",
    geometry: "p-delta",
    loads: [{ dir: "X", function: "H1", scale: 9.80665 }],
    steps: { count: 100, dt: 0.01 },
    integration: { method: "hht", alpha: -0.1 },
    substeps: { max: 0.005, min: 1e-6 },
    tolerance: 1e-6,
    mass_source: "MS2",
    modal: "Modal2",
    damping: {
      rayleigh: { periods: [0.2, 1.5], ratios: [0.02, 0.05], fibers: "tangent" },
      modal: { ratio: 0.03 },
    },
    output: {
      envelopes: ["primary", "frames", "components"],
      snapshots: { at_peak_of: ["roof"], times: [0.25] },
    },
  };

  it("reads and writes every direct-integration field and omits defaults", () => {
    const m = add(directBase(), DIRECT);
    expect(m.history_cases).toEqual([DIRECT]);

    // Defaults omitted: nonlinear: false, geometry: "none", Newmark (0.5, 0.25), missing fibers.
    // A written fibers: "initial" is preserved (missing means walls: initial, fiber-frame hinges: tangent).
    // Empty output.envelopes (`[]`) means "keep none" (S5) and is preserved; missing means "keep all".
    const m2 = add(directBase(), {
      id: "DH_DEF",
      type: "direct",
      nonlinear: false,
      geometry: "none",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 50, dt: 0.02 },
      integration: { method: "newmark", gamma: 0.5, beta: 0.25 },
      damping: { rayleigh: { mass: 0.1, stiffness: 0.002 } },
      output: { envelopes: [] },
    });
    expect(m2.history_cases![0]).toEqual({
      id: "DH_DEF",
      type: "direct",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 50, dt: 0.02 },
      damping: { rayleigh: { mass: 0.1, stiffness: 0.002 } },
      output: { envelopes: [] },
    });

    // Custom Newmark saves only the parameters differing from defaults.
    const m3 = add(directBase(), {
      id: "DH_NM",
      type: "direct",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 50, dt: 0.02 },
      integration: { method: "newmark", gamma: 0.6, beta: 0.25 },
    });
    expect(m3.history_cases![0].integration).toEqual({ method: "newmark", gamma: 0.6 });
  });

  it("keeps unshown fields (output.histories and unknown fields) on Apply for both modal and direct cases", () => {
    const extraDirect = {
      ...DIRECT,
      output: { ...DIRECT.output, histories: { custom: true } },
      extra_tag: "keep-direct",
    } as HistoryCase & { extra_tag: string };
    let m = add(directBase(), extraDirect);
    m = applyCommand(m, "historyCase.set", { oldId: "DH1", historyCase: { ...m.history_cases![0], tolerance: 1e-7 } });
    const savedDirect = m.history_cases![0] as HistoryCase & { extra_tag?: string };
    expect(savedDirect.type).toBe("direct");
    expect(savedDirect.tolerance).toBe(1e-7);
    expect(savedDirect.output?.histories).toEqual({ custom: true });
    expect(savedDirect.extra_tag).toBe("keep-direct");

    const extraModal = {
      ...TH2,
      output: { ...TH2.output, histories: ["m1"] },
      extra_modal: 42,
    } as HistoryCase & { extra_modal: number };
    let mm = add(base(), extraModal);
    mm = applyCommand(mm, "historyCase.set", { oldId: "TH2", historyCase: { ...mm.history_cases![0], steps: { count: 60, dt: 0.02 } } });
    const savedModal = mm.history_cases![0] as HistoryCase & { extra_modal?: number };
    expect(savedModal.type).toBe("modal");
    expect(savedModal.output?.histories).toEqual(["m1"]);
    expect(savedModal.extra_modal).toBe(42);
  });

  it("refuses every invalid direct-integration setting (matching solver/src/check/history.rs)", () => {
    const m = directBase();
    const set = (patch: Partial<HistoryCase>) => () => add(m, { ...DIRECT, ...patch });

    refused(set({ start: "periodic" }), "err.hcDirectPeriodic");
    refused(set({ mass_source: "NOPE" }), "err.unknownMassSource");
    refused(set({ continue_from: "LIN" }), "err.hcContinueNotNonlinear");
    refused(set({ continue_from: "NOPE" }), "err.hcContinueNotNonlinear");
    refused(set({ nonlinear: false, continue_from: "G", geometry: undefined }), "err.hcContinueNeedsNonlinear");
    refused(set({ continue_from: undefined, geometry: "p-delta" }), "err.hcPdeltaNeedsStart");
    refused(set({ nonlinear: false, continue_from: undefined, geometry: "p-delta" }), "err.hcPdeltaNeedsStart");
    refused(set({ integration: { method: "newmark", gamma: 0.4 } }), "err.hcNewmarkGamma");
    refused(set({ integration: { method: "newmark", beta: 0 } }), "err.hcNewmarkBeta");
    refused(set({ integration: { method: "hht", alpha: -0.4 } }), "err.hcAlpha");
    refused(set({ integration: { method: "hht", alpha: 0.05 } }), "err.hcAlpha");
    refused(set({ substeps: { max: 0, min: 1e-6 } }), "err.hcSubstepsOrder");
    refused(set({ substeps: { max: 0.002, min: 0.005 } }), "err.hcSubstepsOrder");
    refused(set({ substeps: { min: 0 } }), "err.hcSubstepsOrder");
    refused(set({ substeps: { min: 0.02 } }), "err.hcSubstepsOrder");
    refused(set({ tolerance: 0 }), "err.hcTolerance");
    refused(set({ tolerance: -1e-5 }), "err.hcTolerance");
    // Modal case uses MS1 while direct history uses MS2 -> refused naming both.
    refused(set({ modal: "Modal1", mass_source: "MS2" }), "err.hcModalMassSource");
    refused(set({ output: { envelopes: ["bogus" as never] } }), "err.hcEnvelope");

    // Continuing a non-nonlinear-direct history is refused; continuing a nonlinear direct history is allowed.
    const withModal = add(m, { ...TH2, modal: "Modal1" });
    refused(() => add(withModal, { ...DIRECT, id: "DH2", continue_from: "TH2", geometry: undefined }), "err.hcContinueHistoryNotNonlinear");
    const withLinDirect = add(m, { ...DIRECT, id: "DH_LIN", nonlinear: false, continue_from: undefined, geometry: undefined, damping: undefined });
    refused(() => add(withLinDirect, { ...DIRECT, id: "DH2", continue_from: "DH_LIN", geometry: undefined }), "err.hcContinueHistoryNotNonlinear");
    const withOne = add(m, DIRECT);
    const withTwo = add(withOne, { ...DIRECT, id: "DH2", continue_from: "DH1", geometry: undefined });
    expect(withTwo.history_cases!.map((x) => x.id)).toEqual(["DH1", "DH2"]);
  });

  it("keeps a direct case with substeps.max above dt unchanged on Apply", () => {
    const fileCase: HistoryCase = {
      ...DIRECT,
      steps: { count: 100, dt: 0.01 },
      substeps: { max: 0.02, min: 1e-6 },
    };
    const m = { ...directBase(), history_cases: [fileCase] };
    const applied = applyCommand(m, "historyCase.set", { oldId: fileCase.id, historyCase: fileCase });
    expect(applied.history_cases![0]).toEqual(fileCase);
  });

  it("follows renames and blocks deletion of continue_from and mass_source", () => {
    let m = add(directBase(), DIRECT);
    m = applyCommand(m, "loadCase.set", { oldId: "G", loadCase: { id: "GRAV", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} } });
    expect(m.history_cases![0].continue_from).toBe("GRAV");
    refused(() => applyCommand(m, "loadCase.delete", { id: "GRAV" }), "err.caseInCase");
  });

  it("round-trips damping.rayleigh.hinges: keeps undamped, omits initial, and leaves missing key unchanged", () => {
    const baseCase: HistoryCase = {
      id: "DH_H",
      type: "direct",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 50, dt: 0.02 },
      damping: { rayleigh: { mass: 0.1, stiffness: 0.002 } },
    };

    // "undamped" is read and written back.
    const mUndamped = add(directBase(), {
      ...baseCase,
      damping: { rayleigh: { mass: 0.1, stiffness: 0.002, hinges: "undamped" } },
    });
    expect(mUndamped.history_cases![0].damping?.rayleigh).toEqual({ mass: 0.1, stiffness: 0.002, hinges: "undamped" });

    // "initial" is read and written back as omitted (same default-omission rule as fibers: "initial").
    const mInit = add(directBase(), {
      ...baseCase,
      damping: { rayleigh: { mass: 0.1, stiffness: 0.002, hinges: "initial" } },
    });
    expect(mInit.history_cases![0].damping?.rayleigh).toEqual({ mass: 0.1, stiffness: 0.002 });
    expect("hinges" in mInit.history_cases![0].damping!.rayleigh!).toBe(false);

    // A case without the key stays byte for byte identical.
    const before = JSON.stringify(baseCase);
    const mOmitted = add(directBase(), baseCase);
    expect(JSON.stringify(mOmitted.history_cases![0])).toBe(before);
  });

  it("shows hinge damping only when Rayleigh damping is active and the model has a frame hinge", () => {
    const noFrames = directBase();
    expect(hasFrameHinges(noFrames)).toBe(false);
    expect(showHingeDamping(noFrames, true)).toBe(false);
    expect(showHingeDamping(noFrames, false)).toBe(false);

    const plainFrame = normalizeModel({
      ...noFrames,
      frames: [{ id: "F1", nodes: ["1", "2"], material: "M", section: "S" }],
    });
    expect(hasFrameHinges(plainFrame)).toBe(false);
    expect(showHingeDamping(plainFrame, true)).toBe(false);

    const emptyHinges = normalizeModel({
      ...noFrames,
      frames: [{ id: "F1", nodes: ["1", "2"], material: "M", section: "S", hinges: [] }],
    });
    expect(hasFrameHinges(emptyHinges)).toBe(false);
    expect(showHingeDamping(emptyHinges, true)).toBe(false);

    const withHinge = normalizeModel({
      ...noFrames,
      hinge_properties: [{ id: "H1", type: "single", direction: "M3", points: [[0, 0], [0.01, 100]] }],
      frames: [{ id: "F1", nodes: ["1", "2"], material: "M", section: "S", hinges: [{ property: "H1", at: 0 }] }],
    });
    expect(hasFrameHinges(withHinge)).toBe(true);
    expect(showHingeDamping(withHinge, false)).toBe(false);
    expect(showHingeDamping(withHinge, true)).toBe(true);

    const onlyFiberFrame = normalizeModel({
      ...noFrames,
      hinge_properties: [{ id: "FF1", type: "fiber-frame", length: 0.4 }],
      frames: [{ id: "F1", nodes: ["1", "2"], material: "M", section: "S", hinges: [{ property: "FF1", at: 0 }] }],
    });
    expect(hasFrameHinges(onlyFiberFrame)).toBe(false);
    expect(showHingeDamping(onlyFiberFrame, true)).toBe(false);
  });

  it("refuses an invalid damping.rayleigh.hinges value with the solver's message", () => {
    const m = directBase();
    let caught: unknown;
    try {
      add(m, {
        ...DIRECT,
        damping: { rayleigh: { mass: 0.1, stiffness: 0.002, hinges: "tangent" as never } },
      });
    } catch (x) {
      caught = x;
    }
    expect(caught).toBeInstanceOf(EditError);
    expect((caught as EditError).key).toBe("err.hcHingeDamping");
    expect(editErrorText(caught as EditError, "en")).toContain("unknown variant `tangent`, expected `undamped` or `initial`");
    expect(editErrorText(caught as EditError, "id")).not.toMatch(/err\./);
  });

  it("refuses every invalid Rayleigh period_ratios / mode and modal max_frequency mirroring the solver", () => {
    const m = directBase();
    const setDirect = (patch: Partial<HistoryCase>) => () => add(m, { ...DIRECT, ...patch });
    const setModal = (patch: Partial<HistoryCase>) => () =>
      add(m, {
        id: "MH1",
        type: "modal",
        loads: [{ dir: "X", function: "H1" }],
        steps: { count: 10, dt: 0.01 },
        ...patch,
      });

    // Period ratios value checks (two distinct finite values > 0).
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.5, 0.5], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosValues");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosValues");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [-0.9, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosValues");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [Infinity, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosValues");

    // Conflicts with periods, frequencies, mass, stiffness.
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], periods: [1, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosConflict");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], frequencies: [1, 5], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosConflict");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], mass: 0.1, ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosConflict");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], stiffness: 0.01, ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosConflict");

    // Missing or negative ratios.
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2] } } }), "err.hcPeriodRatiosNeedsRatios");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], ratios: [-0.01, 0.02] } } }), "err.hcPeriodRatiosRatios");

    // Modal case required, and mode >= 1 integer, and mode only with period_ratios.
    refused(setDirect({ mass_source: undefined, modal: undefined, damping: { rayleigh: { period_ratios: [0.9, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosNeedsModal");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], mode: 0, ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosMode");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { period_ratios: [0.9, 0.2], mode: 1.5, ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosMode");
    refused(setDirect({ modal: "Modal2", damping: { rayleigh: { mass: 0.1, stiffness: 0.01, mode: 1 } } }), "err.hcModeNeedsPeriodRatios");

    // Not on a modal history.
    refused(setModal({ damping: { rayleigh: { period_ratios: [0.9, 0.2], ratios: [0.02, 0.02] } } }), "err.hcPeriodRatiosDirectOnly");
    refused(setModal({ damping: { rayleigh: { mass: 0.1, stiffness: 0.01 } } }), "err.hcRayleighDirectOnly");

    // Modal damping max_frequency: finite > 0, direct histories only.
    refused(setDirect({ modal: "Modal2", damping: { modal: { ratio: 0.02, max_frequency: 0 } } }), "err.hcMaxFreqPositive");
    refused(setDirect({ modal: "Modal2", damping: { modal: { ratio: 0.02, max_frequency: -10 } } }), "err.hcMaxFreqPositive");
    refused(setDirect({ modal: "Modal2", damping: { modal: { ratio: 0.02, max_frequency: Infinity } } }), "err.hcMaxFreqPositive");
    refused(setModal({ damping: { modal: { ratio: 0.02, max_frequency: 100 } } }), "err.hcMaxFreqDirectOnly");
  });

  it("round-trips period_ratios, mode, and max_frequency byte-for-byte and treats no-change Apply as a no-op", () => {
    const fileCase: HistoryCase = {
      id: "DH_D5D6",
      type: "direct",
      modal: "Modal1",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 20, dt: 0.01 },
      damping: {
        modal: { ratio: 0.02, max_frequency: 100 },
        rayleigh: { period_ratios: [0.9, 0.2], mode: 1, ratios: [0.005, 0.005] },
      },
    };
    const m = normalizeModel({ ...directBase(), history_cases: [fileCase] });
    const before = JSON.stringify(m);
    const applied = applyCommand(m, "historyCase.set", { oldId: "DH_D5D6", historyCase: fileCase });
    // No-change Apply returns the exact same model reference (no undo entry, not dirty) and byte-for-byte JSON.
    expect(applied).toBe(m);
    expect(JSON.stringify(applied)).toBe(before);

    // Editing another field preserves period_ratios, mode, and max_frequency.
    const edited = applyCommand(m, "historyCase.set", {
      oldId: "DH_D5D6",
      historyCase: { ...fileCase, steps: { count: 30, dt: 0.01 } },
    });
    expect(edited).not.toBe(m);
    expect(edited.history_cases![0].damping).toEqual(fileCase.damping);
  });

  it("history continuing a history: rules, geometry, ordering, loops, rename, delete, and dependents", () => {
    const baseDirect = (id: string, patch: Partial<HistoryCase> = {}): HistoryCase => ({
      id,
      type: "direct",
      nonlinear: true,
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 20, dt: 0.01 },
      ...patch,
    });

    // (a) Must be nonlinear itself, and continued history must be nonlinear direct before it.
    let m = add(directBase(), baseDirect("H1"));
    refused(() => add(m, baseDirect("H2", { nonlinear: false, continue_from: "H1" })), "err.hcContinueNeedsNonlinear");
    // Out-of-order check directly via checkHistoryCase:
    const outOfOrder = { ...directBase(), history_cases: [baseDirect("H2", { continue_from: "H1" }), baseDirect("H1")] };
    refused(() => checkHistoryCase(outOfOrder, outOfOrder.history_cases[0]), "err.hcContinueHistoryOrder");

    // (b) Geometry: left out keeps H1's; written must equal H1's own field.
    m = add(m, baseDirect("H2", { continue_from: "H1" }));
    expect(m.history_cases![1].geometry).toBeUndefined();
    refused(() => add(m, baseDirect("H3", { continue_from: "H1", geometry: "p-delta" })), "err.hcContinueHistoryGeometry");
    refused(() => add(m, baseDirect("H3", { continue_from: "H1", geometry: "none" })), "err.hcContinueHistoryGeometry");

    // With H1 having P-Delta (via static start G): H2 with p-delta passes and keeps it; H2 with none refused.
    let mPd = add(directBase(), baseDirect("H1", { continue_from: "G", geometry: "p-delta" }));
    mPd = add(mPd, baseDirect("H2", { continue_from: "H1", geometry: "p-delta" }));
    expect(mPd.history_cases![1].geometry).toBe("p-delta");
    refused(() => add(mPd, baseDirect("H3", { continue_from: "H1", geometry: "none" })), "err.hcContinueHistoryGeometry");

    // (c) Ordering: unrelated cases keep their order; continued case placed before the case that continues it.
    let mOrd = directBase();
    mOrd = add(mOrd, baseDirect("X"));
    mOrd = add(mOrd, baseDirect("A"));
    mOrd = add(mOrd, baseDirect("Y"));
    mOrd = add(mOrd, baseDirect("B"));
    mOrd = add(mOrd, baseDirect("Z"));
    mOrd = applyCommand(mOrd, "historyCase.set", { oldId: "A", historyCase: baseDirect("A", { continue_from: "B" }) });
    expect(mOrd.history_cases!.map((x) => x.id)).toEqual(["X", "Y", "B", "A", "Z"]);
    // namableHistories excludes self and transitive dependents.
    expect(namableHistories(mOrd, "B")).toEqual(["X", "Y", "Z"]);
    expect(namableHistories(mOrd, "A")).toEqual(["X", "Y", "B", "Z"]);
    // Loop refused as err.namedLoop (2-cycle and self-loop).
    refused(
      () => applyCommand(mOrd, "historyCase.set", { oldId: "B", historyCase: baseDirect("B", { continue_from: "A" }) }),
      "err.namedLoop",
    );
    refused(
      () => applyCommand(mOrd, "historyCase.set", { oldId: "X", historyCase: baseDirect("X", { continue_from: "X" }) }),
      "err.namedLoop",
    );

    // (d) Rename follows continue_from; delete refused while another history continues it.
    let mDep = applyCommand(mPd, "historyCase.set", {
      oldId: "H1",
      historyCase: { ...mPd.history_cases![0], id: "H1_REN" },
    });
    expect(mDep.history_cases![1].continue_from).toBe("H1_REN");
    refused(() => applyCommand(mDep, "historyCase.delete", { id: "H1_REN" }), "err.caseInCase");

    // Changing H1_REN so H2 no longer passes (type -> modal, nonlinear -> false, or geometry changed when H2 wrote it) is refused naming H2.
    const checkNamedDep = (fn: () => unknown, key: string) => {
      let caught: unknown;
      try {
        fn();
      } catch (e) {
        caught = e;
      }
      expect(caught).toBeInstanceOf(EditError);
      expect((caught as EditError).key).toBe(key);
      expect(editErrorText(caught as EditError, "en")).toContain("H2");
      expect(editErrorText(caught as EditError, "id")).toContain("H2");
    };
    checkNamedDep(
      () => applyCommand(mDep, "historyCase.set", { oldId: "H1_REN", historyCase: { ...mDep.history_cases![0], type: "modal", continue_from: undefined, geometry: undefined, nonlinear: undefined } }),
      "err.hcContinueHistoryNotNonlinear",
    );
    checkNamedDep(
      () => applyCommand(mDep, "historyCase.set", { oldId: "H1_REN", historyCase: { ...mDep.history_cases![0], nonlinear: false, continue_from: undefined, geometry: undefined } }),
      "err.hcContinueHistoryNotNonlinear",
    );
    checkNamedDep(
      () => applyCommand(mDep, "historyCase.set", { oldId: "H1_REN", historyCase: { ...mDep.history_cases![0], geometry: undefined } }),
      "err.hcContinueHistoryGeometry",
    );

    // When H2 leaves geometry out, changing H1_REN's geometry succeeds.
    mDep = applyCommand(mDep, "historyCase.set", { oldId: "H2", historyCase: { ...mDep.history_cases![1], geometry: undefined } });
    mDep = applyCommand(mDep, "historyCase.set", { oldId: "H1_REN", historyCase: { ...mDep.history_cases![0], geometry: undefined } });
    expect(mDep.history_cases![0].geometry).toBeUndefined();
  });

  it("P-Delta from rest: accepted with P-Delta loads and preserved on open+Apply, refused without them", () => {
    const restPdelta: HistoryCase = {
      id: "DH_PD",
      type: "direct",
      nonlinear: true,
      geometry: "p-delta",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 20, dt: 0.01 },
    };

    // Without P-Delta loads (none, mass, or empty loads) -> refused.
    refused(() => add(directBase(), restPdelta), "err.hcPdeltaNeedsStart");
    refused(() => add(normalizeModel({ ...directBase(), p_delta: { method: "mass" } }), restPdelta), "err.hcPdeltaNeedsStart");
    refused(() => add(normalizeModel({ ...directBase(), p_delta: { method: "loads", loads: [] } }), restPdelta), "err.hcPdeltaNeedsStart");

    // With P-Delta loads -> accepted, and open + Apply keeps geometry: "p-delta".
    const withPdLoads = normalizeModel({
      ...directBase(),
      p_delta: { method: "loads", loads: [{ pattern: "DEAD", scale: 1 }] },
    });
    const m = add(withPdLoads, restPdelta);
    expect(m.history_cases![0].geometry).toBe("p-delta");
    const applied = applyCommand(m, "historyCase.set", { oldId: "DH_PD", historyCase: m.history_cases![0] });
    expect(applied).toBe(m);
    expect(applied.history_cases![0].geometry).toBe("p-delta");
  });

  it("first_value: kept for applied, omitted for balanced, removed with start, refused elsewhere", () => {
    const h1: HistoryCase = {
      id: "H1",
      type: "direct",
      nonlinear: true,
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 20, dt: 0.01 },
    };
    let m = add(directBase(), h1);

    // Balanced on a history continuing a history is accepted and omitted from the saved case.
    m = add(m, { ...h1, id: "H2_BAL", continue_from: "H1", first_value: "balanced" });
    expect("first_value" in m.history_cases![1]).toBe(false);

    // Applied on a history continuing a history is kept.
    m = add(m, { ...h1, id: "H2_APP", continue_from: "H1", first_value: "applied" });
    expect(m.history_cases![2].first_value).toBe("applied");

    // Changing Start to rest or static case with first_value cleared removes it cleanly.
    const changed = applyCommand(m, "historyCase.set", {
      oldId: "H2_APP",
      historyCase: { ...m.history_cases![2], continue_from: "G", first_value: undefined },
    });
    expect("first_value" in changed.history_cases![2]).toBe(false);

    // Refused elsewhere: from rest, after static case, on modal history, or invalid value.
    refused(() => add(m, { ...h1, id: "BAD_REST", first_value: "applied" }), "err.hcFirstValueNeedsHistory");
    refused(() => add(m, { ...h1, id: "BAD_REST_B", first_value: "balanced" }), "err.hcFirstValueNeedsHistory");
    refused(() => add(m, { ...h1, id: "BAD_STATIC", continue_from: "G", first_value: "applied" }), "err.hcFirstValueNeedsHistory");
    refused(() => add(m, { ...h1, id: "BAD_VAL", continue_from: "H1", first_value: "zero" as never }), "err.hcFirstValue");
    refused(() => add(m, { ...TH2, id: "BAD_MODAL", first_value: "applied" }), "err.hcDirectOnlyField");
    refused(() => add(m, { ...TH2, id: "BAD_MODAL_B", first_value: "balanced" }), "err.hcDirectOnlyField");
  });

  it("caseStatus follows continue_from of histories through a chain of two", () => {
    const h = (id: string, continue_from?: string): HistoryCase => ({
      id,
      type: "direct",
      nonlinear: true,
      continue_from,
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 10, dt: 0.01 },
    });
    const m = normalizeModel({
      ...directBase(),
      history_cases: [h("H1", "G"), h("H2", "H1"), h("H3", "H2")],
    });

    // Static case G stopped short -> H1, H2, H3 are all afterStopped via G, how: "continues".
    const rStaticStopped = {
      cases: [
        { id: "G", level: 0.5 },
        { id: "H1" },
        { id: "H2" },
        { id: "H3" },
      ],
    } as Results;
    expect(caseStatus(m, rStaticStopped, "H1")).toEqual({ kind: "afterStopped", via: "G", how: "continues" });
    expect(caseStatus(m, rStaticStopped, "H2")).toEqual({ kind: "afterStopped", via: "G", how: "continues" });
    expect(caseStatus(m, rStaticStopped, "H3")).toEqual({ kind: "afterStopped", via: "G", how: "continues" });

    // G finished, H1 stopped early -> H2 and H3 are afterStopped via H1, how: "continues".
    const rHistStopped = {
      cases: [
        { id: "G", level: 1 },
        { id: "H1", stopped: "step failed" },
        { id: "H2" },
        { id: "H3" },
      ],
    } as Results;
    expect(caseStatus(m, rHistStopped, "H1")).toEqual({ kind: "stoppedEarly", reason: "step failed" });
    expect(caseStatus(m, rHistStopped, "H2")).toEqual({ kind: "afterStopped", via: "H1", how: "continues" });
    expect(caseStatus(m, rHistStopped, "H3")).toEqual({ kind: "afterStopped", via: "H1", how: "continues" });
  });

  it("switching direct <-> modal strips other-type fields while raw files with them stay refused", () => {
    const h1: HistoryCase = {
      id: "H1",
      type: "direct",
      nonlinear: true,
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 10, dt: 0.01 },
    };
    const h2: HistoryCase = {
      id: "H2",
      type: "direct",
      nonlinear: true,
      continue_from: "H1",
      first_value: "applied",
      factor: "kept",
      iterations: { newton: 12, stall: 6 },
      line_search: { trials: 3, tolerance: 0.5 },
      on_no_balance: { action: "carry", limit: 0.02, in_a_row: 5 },
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 10, dt: 0.01 },
      damping: { modal: { ratio: 0.05 } },
    };
    const mh: HistoryCase = {
      id: "MH",
      type: "modal",
      start: "periodic",
      loads: [{ dir: "X", function: "H1" }],
      steps: { count: 10, dt: 0.01 },
      damping: { modal: { ratio: 0.05 } },
    };
    let m = add(directBase(), h1);
    m = add(m, h2);
    m = add(m, mh);

    // Raw modal cases with each direct-only field stay refused (file check).
    for (const extra of [
      { first_value: "applied" as const },
      { factor: "kept" as const },
      { iterations: { newton: 12 } },
      { line_search: { trials: 3 } },
      { on_no_balance: "stop" as const },
    ]) {
      refused(() => checkHistoryCase(m, { ...mh, ...extra }), "err.hcDirectOnlyField");
    }
    refused(() => checkHistoryCase(m, { ...h1, start: "periodic" }), "err.hcDirectPeriodic");

    // Stripping direct-only fields lets H2 switch to linear modal cleanly.
    const asModal = stripDirectOnlyFields({ ...m.history_cases![1], type: "modal", nonlinear: undefined, substeps: undefined, tolerance: undefined, damping: { modal: { ratio: 0.05 } } });
    const mModal = applyCommand(m, "historyCase.set", { oldId: "H2", historyCase: asModal });
    const savedModal = mModal.history_cases!.find((x) => x.id === "H2")!;
    expect(savedModal.type).toBe("modal");
    for (const k of ["first_value", "factor", "iterations", "line_search", "on_no_balance", "nonlinear", "continue_from"] as const) {
      expect(savedModal[k]).toBeUndefined();
    }

    // Stripping modal-only fields lets MH switch to direct cleanly.
    const asDirect = stripModalOnlyFields({ ...m.history_cases![2], type: "direct", damping: { modal: { ratio: 0.05 } } });
    const mDirect = applyCommand(m, "historyCase.set", { oldId: "MH", historyCase: asDirect });
    const savedDirect = mDirect.history_cases!.find((x) => x.id === "MH")!;
    expect(savedDirect.type).toBe("direct");
    expect(savedDirect.start).toBeUndefined();
  });
});
