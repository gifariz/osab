import { describe, expect, it } from "vitest";

import { editErrorText } from "../i18n/editError";
import { caseStatus, notRunStoppedReason } from "../model/caseStatus";
import { normalizeModel } from "../model/io/normalize";
import {
  EditError,
  deleteLoadCase,
  runCaseIds,
  setBucklingCase,
  setHistoryCase,
  setLoadCase,
  setModalCase,
} from "../model/ops";
import { setSpectrumCase } from "../model/spectrum";
import {
  caseEndInventory,
  singleStagedCaseModel,
  stageInventory,
  stageResultContext,
} from "../model/stages";
import type { CaseResult, Model, Results } from "../model/types";

function refused(fn: () => unknown, key: string): EditError {
  let caught: unknown;
  try {
    fn();
  } catch (e) {
    caught = e;
  }
  expect(caught, key).toBeInstanceOf(EditError);
  const err = caught as EditError;
  expect(err.key).toBe(key);
  expect(editErrorText(err, "en")).not.toMatch(/^err\./);
  expect(editErrorText(err, "id")).not.toMatch(/^err\./);
  return err;
}

function makeBase(): Model {
  return normalizeModel({
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "M", E: 30e6, nu: 0.2, weight: 24 }],
    sections: [
      { id: "S1", A: 0.16, I33: 0.002, I22: 0.002, J: 0.001 },
      { id: "S2", A: 0.25, I33: 0.005, I22: 0.005, J: 0.002 },
    ],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
      { id: "3", x: 4, y: 0, z: 0 },
      { id: "4", x: 4, y: 0, z: 3 },
    ],
    supports: [
      { node: "1", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
      { node: "3", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
    ],
    frames: [
      { id: "C1", nodes: ["1", "2"], section: "S1", material: "M" },
      { id: "C2", nodes: ["3", "4"], section: "S1", material: "M" },
      { id: "B1", nodes: ["2", "4"], section: "S1", material: "M" },
      { id: "PROP", nodes: ["1", "4"], section: "S1", material: "M" },
    ],
    groups: [
      { id: "FRAME", frames: ["C1", "C2", "B1"] },
      { id: "PROP", frames: ["PROP"] },
      { id: "COL1", frames: ["C1"] },
    ],
    load_patterns: [
      { id: "DL", type: "dead", self_weight: 1 },
      { id: "LL", type: "live", self_weight: 0, frame_loads: [{ element: "B1", w: -10, dir: "Z" }] },
    ],
    load_cases: [
      {
        id: "BUILD",
        loads: [],
        nonlinear: {
          geometry: "p-delta",
          save_stages: "each",
          stages: [
            { name: "S1", add: [{ group: "FRAME" }, { group: "PROP" }], loads: [{ pattern: "DL", on: "added" }] },
            { name: "S2", remove: [{ group: "PROP" }] },
          ],
        },
      },
    ],
    modal_cases: [{ id: "Modal", modes: 3 }],
    spectrum_functions: [{ id: "SF", points: [[0, 1], [1, 1]] }],
    time_functions: [{ id: "TF", points: [[0, 0], [1, 1]] }],
  });
}

describe("cases after construction stages (Part 6)", () => {
  it("rule 6a: refuses program-made wind/seismic loads on the end of stages while a part is missing (lists up to 5)", () => {
    const m = normalizeModel({
      ...makeBase(),
      load_patterns: [
        ...makeBase().load_patterns,
        {
          id: "EQX",
          type: "seismic",
          self_weight: 0,
          auto: "asce7-16",
          seismic: { ss: 1, s1: 0.4, site: "D", R: 5, ie: 1, Cd: 4, directions: [{ dir: "X" }] },
        } as never,
      ],
    });
    const err = refused(
      () => setLoadCase(m, null, { id: "SEIS_AFTER", loads: [{ pattern: "EQX", scale: 1 }], stiffness_from: "BUILD" }),
      "err.stagedAutoLateralMissing",
    );
    expect(editErrorText(err, "en")).toContain("frame PROP");
    expect(editErrorText(err, "en")).toContain("1 object is");
  });

  it("rule 6b: refuses a staged case continuing a P-Delta case without its own P-Delta if it changes a section or adds a removed part back", () => {
    const m = makeBase();
    refused(
      () =>
        setLoadCase(m, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            stages: [
              { name: "REM_C1", remove: [{ group: "COL1" }] },
              { name: "RE_C1", add: [{ group: "COL1" }] },
            ],
          },
        }),
      "err.stagedKeptPDelta",
    );
    refused(
      () =>
        setLoadCase(m, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            stages: [{ name: "THICKEN", change: [{ group: "COL1", section: "S2" }] }],
          },
        }),
      "err.stagedKeptPDelta",
    );
    const ok = setLoadCase(m, null, {
      id: "BUILD2",
      loads: [],
      nonlinear: {
        continue_from: "BUILD",
        geometry: "p-delta",
        stages: [{ name: "THICKEN", change: [{ group: "COL1", section: "S2" }] }],
      },
    });
    expect(ok.load_cases.some((c) => c.id === "BUILD2")).toBe(true);
  });

  it("rule 6c: refuses response spectrum or modal history on a modal case at the end of a nonlinear/staged case (cracked still allowed for spectrum)", () => {
    let m = makeBase();
    m = setModalCase(m, null, { id: "M_STG", modes: 3, stiffness_from: "BUILD" });
    refused(
      () => setSpectrumCase(m, null, { id: "RS_STG", modal: "M_STG", loads: [{ dir: "X", function: "SF", scale: 1 }] }),
      "err.spectrumModalNl",
    );
    refused(
      () =>
        setHistoryCase(m, null, {
          id: "MH_STG",
          type: "modal",
          modal: "M_STG",
          steps: { count: 10, dt: 0.01 },
          loads: [{ dir: "X", function: "TF", scale: 1 }],
        }),
      "err.modalUsedByHistoryNl",
    );
    let m2 = makeBase();
    m2 = setSpectrumCase(m2, null, { id: "RS1", modal: "Modal", loads: [{ dir: "X", function: "SF", scale: 1 }] });
    refused(
      () => setModalCase(m2, "Modal", { id: "Modal", modes: 3, stiffness_from: "BUILD" }),
      "err.modalUsedBySpectrumNl",
    );
  });

  it("rule 6d: refuses first modal case at the end of nonlinear/staged case while an auto load needs periods from modes", () => {
    const m = normalizeModel({
      ...makeBase(),
      load_patterns: [
        ...makeBase().load_patterns,
        {
          id: "EQ_MOD",
          type: "seismic",
          self_weight: 0,
          auto: "asce7-16",
          seismic: { ss: 1, s1: 0.4, site: "D", R: 5, ie: 1, Cd: 4, period: "program", directions: [{ dir: "X" }] },
        } as never,
      ],
    });
    refused(
      () => setModalCase(m, "Modal", { id: "Modal", modes: 3, stiffness_from: "BUILD" }),
      "err.modalFirstNlAutoModes",
    );
  });

  it("rule 6e: refuses direct history after stages with modal damping unless its modal case stands on the same end", () => {
    let m = makeBase();
    m = setModalCase(m, null, { id: "M_BUILD", modes: 3, stiffness_from: "BUILD" });
    refused(
      () =>
        setHistoryCase(m, null, {
          id: "DH_BAD",
          type: "direct",
          nonlinear: true,
          continue_from: "BUILD",
          modal: "Modal",
          damping: { modal: { ratio: 0.05 } },
          steps: { count: 10, dt: 0.01 },
          loads: [{ dir: "X", function: "TF", scale: 1 }],
        }),
      "err.hcStagedModalEnd",
    );
    const ok = setHistoryCase(m, null, {
      id: "DH_OK",
      type: "direct",
      nonlinear: true,
      continue_from: "BUILD",
      modal: "M_BUILD",
      damping: { modal: { ratio: 0.05 } },
      steps: { count: 10, dt: 0.01 },
      loads: [{ dir: "X", function: "TF", scale: 1 }],
    });
    expect(ok.history_cases?.some((c) => c.id === "DH_OK")).toBe(true);
  });

  it("rule 6f: refuses self-weight on a part whose section changed in an earlier staged case in the chain", () => {
    let m = makeBase();
    m = setLoadCase(m, "BUILD", {
      id: "BUILD",
      loads: [],
      nonlinear: {
        geometry: "p-delta",
        stages: [
          { name: "S1", add: [{ group: "FRAME" }] },
          { name: "S2", change: [{ group: "COL1", section: "S2" }] },
        ],
      },
    });
    refused(
      () =>
        setLoadCase(m, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            geometry: "p-delta",
            stages: [{ name: "SW", loads: [{ pattern: "DL", on: "all" }] }],
          },
        }),
      "err.stagedSelfWeightChanged",
    );
  });

  it("item 3: singleStagedCaseModel and stageInventory carry the predecessor chain through staged and nonlinear cases", () => {
    let m = makeBase();
    m = setLoadCase(m, null, {
      id: "BUILD2",
      loads: [],
      nonlinear: {
        continue_from: "BUILD",
        geometry: "p-delta",
        stages: [{ name: "REM_B1", remove: [{ group: "COL1" }] }],
      },
    });
    const sub = singleStagedCaseModel(m, m.load_cases.find((c) => c.id === "BUILD2")!);
    expect(sub.load_cases.map((c) => c.id)).toEqual(["BUILD", "BUILD2"]);

    const inv = stageInventory(m, "BUILD2", 0);
    expect(inv).not.toBeNull();
    expect(inv!.frames.has("PROP")).toBe(false);
    expect(inv!.frames.has("C1")).toBe(false);
    expect(inv!.frames.has("C2")).toBe(true);
    expect(inv!.frames.has("B1")).toBe(true);

    m = setLoadCase(m, null, { id: "LIN_AFTER", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "BUILD" });
    const endInv = caseEndInventory(m, "LIN_AFTER");
    expect(endInv!.frames.has("PROP")).toBe(false);
    expect(endInv!.frames.has("B1")).toBe(true);
    const rLin: CaseResult = { id: "LIN_AFTER", displacements: [], reactions: [], frames: [] };
    expect(stageResultContext(m, null, rLin, null).absent?.frames).toEqual(["PROP"]);
  });

  it("item 5 & runCaseIds: stopped 'not run: ' yields failed status with reason, and buckling cases are in runCaseIds", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "LIN_AFTER", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "BUILD" });
    m = setBucklingCase(m, null, { id: "BK_AFTER", loads: [{ pattern: "LL", scale: 1 }], modes: 2, stiffness_from: "BUILD" });

    expect(runCaseIds(m)).toContain("BK_AFTER");

    const results: Results = {
      cases: [
        { id: "BUILD", stopped: "stage S1: unstable", displacements: [], reactions: [], frames: [] },
        { id: "LIN_AFTER", stopped: "not run: BUILD stopped", displacements: [], reactions: [], frames: [] },
      ],
      notes: [],
    } as unknown as Results;
    expect(notRunStoppedReason(results.cases[1])).toBe("BUILD stopped");
    const st = caseStatus(m, results, "LIN_AFTER");
    expect(st).toEqual({ kind: "failed", reason: "BUILD stopped" });
  });

  it("item 7: renaming a staged case follows into dependents, and deleting is refused while named", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "LIN_AFTER", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "BUILD" });
    m = setModalCase(m, null, { id: "M_AFTER", modes: 3, stiffness_from: "BUILD" });
    m = setBucklingCase(m, null, { id: "BK_AFTER", loads: [{ pattern: "LL", scale: 1 }], modes: 2, stiffness_from: "BUILD" });

    refused(() => deleteLoadCase(m, "BUILD"), "err.caseInCase");

    m = setLoadCase(m, "BUILD", { ...m.load_cases[0], id: "STG_MAIN" });
    expect(m.load_cases.find((c) => c.id === "LIN_AFTER")!.stiffness_from).toBe("STG_MAIN");
    expect(m.modal_cases!.find((c) => c.id === "M_AFTER")!.stiffness_from).toBe("STG_MAIN");
    expect(m.buckling_cases!.find((c) => c.id === "BK_AFTER")!.stiffness_from).toBe("STG_MAIN");
  });

  it("checkStagedChains messages translate all fragments into Indonesian without English leftovers", () => {
    const englishLeftovers = [
      "object is",
      "objects are",
      "frame ",
      "and 3 more",
      "changes a section",
      "adds ",
      " back",
      "stage ",
    ];

    // 1a. err.stagedAutoLateralMissing (1 missing frame)
    const eqx = {
      id: "EQX",
      type: "seismic",
      self_weight: 0,
      auto: "asce7-16",
      seismic: { ss: 1, s1: 0.4, site: "D", R: 5, ie: 1, Cd: 4, directions: [{ dir: "X" }] },
    } as never;
    const m1 = normalizeModel({ ...makeBase(), load_patterns: [...makeBase().load_patterns, eqx] });
    const errOne = refused(
      () =>
        setLoadCase(m1, null, {
          id: "SEIS_AFTER",
          loads: [{ pattern: "EQX", scale: 1 }],
          stiffness_from: "BUILD",
        }),
      "err.stagedAutoLateralMissing",
    );
    const idOne = editErrorText(errOne, "id");
    expect(idOne).toContain("1 objek");
    expect(idOne).toContain("batang PROP");
    for (const w of englishLeftovers) expect(idOne).not.toContain(w);

    // 1b. err.stagedAutoLateralMissing (8 missing frames -> "and 3 more" in en, "dan 3 lainnya" in id)
    const extraFrames = Array.from({ length: 7 }, (_, i) => ({
      id: `P${i + 1}`,
      i: "N1",
      j: "N4",
      section: "S1",
    }));
    const m8 = normalizeModel({ ...m1, frames: [...m1.frames, ...extraFrames] });
    const errMany = refused(
      () =>
        setLoadCase(m8, null, {
          id: "SEIS_AFTER",
          loads: [{ pattern: "EQX", scale: 1 }],
          stiffness_from: "BUILD",
        }),
      "err.stagedAutoLateralMissing",
    );
    expect(editErrorText(errMany, "en")).toContain("8 objects are");
    expect(editErrorText(errMany, "en")).toContain("and 3 more");
    const idMany = editErrorText(errMany, "id");
    expect(idMany).toContain("8 objek");
    expect(idMany).toContain("dan 3 lainnya");
    for (const w of englishLeftovers) expect(idMany).not.toContain(w);

    // 2a. err.stagedKeptPDelta: adds frame back
    const errAddBack = refused(
      () =>
        setLoadCase(m1, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            stages: [
              { name: "REM_C1", remove: [{ group: "COL1" }] },
              { name: "RE_C1", add: [{ group: "COL1" }] },
            ],
          },
        }),
      "err.stagedKeptPDelta",
    );
    expect(editErrorText(errAddBack, "en")).toContain("adds frame C1 back");
    const idAddBack = editErrorText(errAddBack, "id");
    expect(idAddBack).toContain("menambahkan kembali batang C1");
    for (const w of englishLeftovers) expect(idAddBack).not.toContain(w);

    // 2b. err.stagedKeptPDelta: changes a section
    const errChange = refused(
      () =>
        setLoadCase(m1, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            stages: [{ name: "THICKEN", change: [{ group: "COL1", section: "S2" }] }],
          },
        }),
      "err.stagedKeptPDelta",
    );
    expect(editErrorText(errChange, "en")).toContain("changes a section");
    const idChange = editErrorText(errChange, "id");
    expect(idChange).toContain("mengubah penampang");
    for (const w of englishLeftovers) expect(idChange).not.toContain(w);

    // 3. err.stagedSelfWeightChanged: stage S of C
    let mSw = makeBase();
    mSw = setLoadCase(mSw, "BUILD", {
      id: "BUILD",
      loads: [],
      nonlinear: {
        geometry: "p-delta",
        stages: [
          { name: "S1", add: [{ group: "FRAME" }] },
          { name: "S2", change: [{ group: "COL1", section: "S2" }] },
        ],
      },
    });
    const errSw = refused(
      () =>
        setLoadCase(mSw, null, {
          id: "BUILD2",
          loads: [],
          nonlinear: {
            continue_from: "BUILD",
            geometry: "p-delta",
            stages: [{ name: "SW", loads: [{ pattern: "DL", on: "all" }] }],
          },
        }),
      "err.stagedSelfWeightChanged",
    );
    expect(editErrorText(errSw, "en")).toContain("frame C1");
    expect(editErrorText(errSw, "en")).toContain("stage S2 of BUILD");
    const idSw = editErrorText(errSw, "id");
    expect(idSw).toContain("batang C1");
    expect(idSw).toContain("tahap S2 dari BUILD");
    for (const w of englishLeftovers) expect(idSw).not.toContain(w);
  });
});
