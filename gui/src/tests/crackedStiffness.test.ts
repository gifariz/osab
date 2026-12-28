import { describe, expect, it } from "vitest";

import { checkModel } from "../model/check";
import { caseStatus } from "../model/caseStatus";
import { normalizeModel } from "../model/io/normalize";
import {
  continuableCases,
  crackedComboProblem,
  crackedOfCase,
  runsAnywayReasons,
  setBucklingCase,
  setHistoryCase,
  setLoadCase,
  setModalCase,
  stiffnessCases,
  upsertCombination,
} from "../model/ops";
import type { Model, Results } from "../model/types";
import { statusText } from "../ui/caseStatus";

function makeBase(): Model {
  return normalizeModel({
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "C30", type: "concrete", fc: 30000, E: 25e6, nu: 0.2, weight: 24 }],
    sections: [{ id: "BM", A: 0.12, I22: 0.0009, I33: 0.0016, J: 0.0012 }],
    area_sections: [{ id: "SLAB", type: "shell-thin", material: "C30", thickness: 0.2 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 4, y: 0, z: 0 },
      { id: "3", x: 4, y: 4, z: 0 },
      { id: "4", x: 0, y: 4, z: 0 },
    ],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: ["uz"] },
      { node: "3", fix: ["uz"] },
      { node: "4", fix: ["uz"] },
    ],
    areas: [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "SLAB" }],
    cracking: {
      min_tension_ratio: 0.0018,
      cover_top: 0.025,
      cover_bottom: 0.025,
      bar_diameter: 0.012,
      rebar_E: 200e6,
      top: { bar_area: 1e-4, spacing: 0.2 },
      bottom: { bar_area: 1.5e-4, spacing: 0.2 },
    },
    time_functions: [{ id: "TF1", dt: 0.1, values: [0, 1, 0] }],
    load_patterns: [
      { id: "DL", type: "dead", self_weight: 1 },
      { id: "LL", type: "live" },
      {
        id: "MULTI",
        type: "live",
        node_loads: [
          { node: "2", fz: -1, step: 1 },
          { node: "2", fz: -2, step: 2 },
        ],
      },
      {
        id: "EQ_PROG",
        type: "seismic",
        auto: "asce7-16",
        seismic: { ss: 1, s1: 0.4, tl: 8, r: 5, ie: 1, period: "program", ct: 0.0488, x: 0.75, dir: "X" },
      },
    ],
    load_cases: [
      { id: "DEAD", loads: [{ pattern: "DL", scale: 1 }] },
      { id: "NL1", loads: [{ pattern: "DL", scale: 1 }], nonlinear: {} },
      { id: "CR1", loads: [{ pattern: "DL", scale: 1 }], cracked: { tolerance: 1e-4, max_iterations: 20 } },
      { id: "CR2", loads: [{ pattern: "DL", scale: 1 }], cracked: { tolerance: 1e-4, max_iterations: 20 } },
    ],
    modal_cases: [{ id: "M_BASE", modes: 4 }],
  });
}

describe("Part 2: cases on a cracked case's stiffness (S4)", () => {
  it("1. splits continuableCases (nonlinear only) from stiffnessCases (nonlinear + cracked)", () => {
    const m = makeBase();
    expect(continuableCases(m, null)).toEqual(["NL1"]);
    expect(stiffnessCases(m, null)).toEqual(["NL1", "CR1", "CR2"]);
    expect(stiffnessCases(m, "CR1")).toEqual(["NL1", "CR2"]);
  });

  it("2a. allows linear static, modal, and buckling cases to take stiffness_from a cracked case", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "LL_CR", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR1" });
    m = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    m = setBucklingCase(m, null, { id: "BK_CR", loads: [{ pattern: "DL", scale: 1 }], modes: 2, stiffness_from: "CR1" });
    expect(crackedOfCase(m, "LL_CR")).toBe("CR1");
    expect(crackedOfCase(m, "M_CR")).toBe("CR1");
    expect(crackedOfCase(m, "BK_CR")).toBe("CR1");
  });

  it("2b. refuses nonlinear continue_from naming a cracked case, and cracked case taking stiffness_from", () => {
    const m = makeBase();
    expect(() =>
      setLoadCase(m, null, { id: "NL_BAD", loads: [{ pattern: "LL", scale: 1 }], nonlinear: { continue_from: "CR1" } }),
    ).toThrow(/err\.namedNotNonlinear/);
    expect(() =>
      setLoadCase(m, null, {
        id: "CR_BAD",
        loads: [{ pattern: "LL", scale: 1 }],
        cracked: { tolerance: 1e-4, max_iterations: 20 },
        stiffness_from: "NL1",
      }),
    ).toThrow(/err\.crackedStiffnessFrom/);
  });

  it("2c. refuses naming a multi-step cracked case, and refuses changing a named cracked/nonlinear case", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "CR_MULTI", loads: [{ pattern: "MULTI", scale: 1 }], cracked: { tolerance: 1e-4, max_iterations: 20 } });
    expect(() => setLoadCase(m, null, { id: "LIN_BAD", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR_MULTI" })).toThrow(/err\.crackedMultiStepTarget/);
    expect(() => setModalCase(m, null, { id: "M_BAD", modes: 4, stiffness_from: "CR_MULTI" })).toThrow(/err\.crackedMultiStepTarget/);
    expect(() => setBucklingCase(m, null, { id: "BK_BAD", loads: [{ pattern: "DL", scale: 1 }], modes: 2, stiffness_from: "CR_MULTI" })).toThrow(/err\.crackedMultiStepTarget/);

    // Dependents prevent making a cracked or nonlinear case linear, or giving a cracked case a multi-step pattern.
    let m2 = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    m2 = setBucklingCase(m2, null, { id: "BK_NL", loads: [{ pattern: "DL", scale: 1 }], modes: 2, stiffness_from: "NL1" });
    expect(() => setLoadCase(m2, "CR1", { id: "CR1", loads: [{ pattern: "DL", scale: 1 }] })).toThrow(/err\.caseNamedByOthers/);
    expect(() => setLoadCase(m2, "CR1", { id: "CR1", loads: [{ pattern: "MULTI", scale: 1 }], cracked: { tolerance: 1e-4, max_iterations: 20 } })).toThrow(/err\.crackedMultiStepInUse/);
    expect(() => setLoadCase(m2, "NL1", { id: "NL1", loads: [{ pattern: "DL", scale: 1 }], nonlinear: null })).toThrow(/err\.caseNamedByOthers/);
  });

  it("2d. refuses first modal on cracked when auto loads need modes, and linear case on cracked with auto-mode pattern", () => {
    const m = makeBase();
    // Base has EQ_PROG which needs modes!
    expect(() => setModalCase(m, "M_BASE", { id: "M_BASE", modes: 4, stiffness_from: "CR1" })).toThrow(/err\.modalFirstCrackedAutoModes/);
    // Second modal case on CR1 is allowed.
    const m2 = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    expect(m2.modal_cases?.some((x) => x.id === "M_CR")).toBe(true);
    // Linear case on cracked with EQ_PROG is refused.
    expect(() => setLoadCase(m, null, { id: "LIN_EQ", loads: [{ pattern: "EQ_PROG", scale: 1 }], stiffness_from: "CR1" })).toThrow(/err\.caseCrackedAutoModes/);
  });

  it("2e. refuses modal history or direct history with modal damping on a modal case on cracked (and modal history on nonlinear)", () => {
    let m = makeBase();
    m = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    m = setModalCase(m, null, { id: "M_NL", modes: 4, stiffness_from: "NL1" });

    expect(() =>
      setHistoryCase(m, null, {
        id: "H_MOD_CR",
        type: "modal",
        modal: "M_CR",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
        damping: { modal: { ratio: 0.05 } },
      }),
    ).toThrow(/err\.historyModalCracked/);

    expect(() =>
      setHistoryCase(m, null, {
        id: "H_DIR_CR",
        type: "direct",
        modal: "M_CR",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
        damping: { modal: { ratio: 0.05 } },
      }),
    ).toThrow(/err\.historyModalCracked/);

    // Direct history naming a cracked modal case (without modal damping) is refused.
    expect(() =>
      setHistoryCase(m, null, {
        id: "H_DIR_CR_NAMED",
        type: "direct",
        modal: "M_CR",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
      }),
    ).toThrow(/err\.historyModalCracked/);

    // Direct history with Rayleigh period_ratios on a cracked modal case is refused.
    expect(() =>
      setHistoryCase(m, null, {
        id: "H_DIR_CR_RAY",
        type: "direct",
        modal: "M_CR",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
        damping: { rayleigh: { period_ratios: [0.2, 1.0], ratios: [0.05, 0.05] } },
      }),
    ).toThrow(/err\.historyModalCracked/);

    // Direct history with Rayleigh period_ratios on the default (first) modal case when it is cracked.
    const mFirstCr: Model = { ...m, modal_cases: [{ id: "M_CR", modes: 4, stiffness_from: "CR1" }] };
    expect(() =>
      setHistoryCase(mFirstCr, null, {
        id: "H_DIR_CR_RAY_DEF",
        type: "direct",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
        damping: { rayleigh: { period_ratios: [0.2, 1.0], ratios: [0.05, 0.05] } },
      }),
    ).toThrow(/err\.historyModalCracked/);

    // Editing a modal case to take stiffness from a cracked case is refused when a direct history uses it
    // via modal name or Rayleigh period_ratios.
    const mM0: Model = {
      ...m,
      load_patterns: m.load_patterns.filter((p) => p.id === "DL" || p.id === "LL"),
      modal_cases: [{ id: "M0", modes: 4 }],
    };
    const mWithNamed = setHistoryCase(mM0, null, {
      id: "H_DIR_NAMED",
      type: "direct",
      modal: "M0",
      loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
      steps: { count: 10, dt: 0.1 },
    });
    expect(() => setModalCase(mWithNamed, "M0", { id: "M0", modes: 4, stiffness_from: "CR1" })).toThrow(/err\.modalUsedByHistoryCracked/);

    const mWithRay: Model = {
      ...mM0,
      history_cases: [
        {
          id: "H_DIR_RAY",
          type: "direct",
          loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
          steps: { count: 10, dt: 0.1 },
          damping: { rayleigh: { period_ratios: [0.2, 1.0], ratios: [0.05, 0.05] } },
        },
      ],
    };
    expect(() => setModalCase(mWithRay, "M0", { id: "M0", modes: 4, stiffness_from: "CR1" })).toThrow(/err\.modalUsedByHistoryCracked/);

    expect(() =>
      setHistoryCase(m, null, {
        id: "H_MOD_NL",
        type: "modal",
        modal: "M_NL",
        loads: [{ pattern: "DL", function: "TF1", scale: 1 }],
        steps: { count: 10, dt: 0.1 },
        damping: { modal: { ratio: 0.05 } },
      }),
    ).toThrow(/err\.modalUsedByHistoryNl/);
  });

  it("3. combinations: same cracked case allows any type; mixed requires single-valued Linear Add", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "L1", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR1" });
    m = setLoadCase(m, null, { id: "L2", loads: [{ pattern: "DL", scale: 1 }], stiffness_from: "CR1" });
    m = setLoadCase(m, null, { id: "L_CR2", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR2" });

    // Same cracked case: Envelope is allowed.
    m = upsertCombination(m, null, { id: "ENV_SAME", type: "envelope", items: [{ case: "L1", scale: 1 }, { case: "L2", scale: 1 }] });
    expect(crackedComboProblem(m, m.load_combinations.find((c) => c.id === "ENV_SAME")!)).toBeNull();

    // Mixed (L1 on CR1 + DEAD linear, or L1 + CR1 itself, or L1 + L_CR2): Linear Add is allowed.
    m = upsertCombination(m, null, { id: "ADD_MIX", type: "linear-add", items: [{ case: "L1", scale: 1 }, { case: "CR1", scale: 1 }] });
    expect(m.load_combinations.some((c) => c.id === "ADD_MIX")).toBe(true);

    // Mixed Envelope is refused, naming L1 and DEAD.
    expect(() =>
      upsertCombination(m, null, { id: "ENV_MIX", type: "envelope", items: [{ case: "L1", scale: 1 }, { case: "DEAD", scale: 1 }] }),
    ).toThrow(/err\.comboCrackedMixed/);

    // Mixed Linear Add containing an Envelope is refused.
    expect(() =>
      upsertCombination(m, null, { id: "ADD_WITH_ENV", type: "linear-add", items: [{ combo: "ENV_SAME", scale: 1 }, { case: "DEAD", scale: 1 }] }),
    ).toThrow(/err\.comboCrackedMixed/);

    // Direct cracked case Envelope is refused.
    expect(() =>
      upsertCombination(m, null, { id: "ENV_CR", type: "envelope", items: [{ case: "CR1", scale: 1 }, { case: "DEAD", scale: 1 }] }),
    ).toThrow(/err\.comboCrackedLinearAdd/);

    // Check Model catches an invalid combination loaded from a file.
    const badFileModel: Model = {
      ...m,
      load_combinations: [...m.load_combinations, { id: "BAD_FILE", type: "envelope", items: [{ case: "L1", scale: 1 }, { case: "L_CR2", scale: 1 }] }],
    };
    const issues = checkModel(badFileModel);
    expect(issues.some((i) => i.level === "error" && typeof i.message === "object" && "key" in i.message && i.message.key === "err.comboCrackedMixed")).toBe(true);
  });

  it("4. runsAnywayReasons reports cases set not to run that running cases depend on (including cracked)", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "L1", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR1" });
    m = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    const reasons = runsAnywayReasons(m, ["CR1"]);
    expect(reasons.get("CR1")).toEqual(expect.arrayContaining(["L1", "M_CR"]));
  });

  it("5. caseStatus marks unconverged cracked case and its dependent cases with the same notConverged status", () => {
    let m = makeBase();
    m = setLoadCase(m, null, { id: "L1", loads: [{ pattern: "LL", scale: 1 }], stiffness_from: "CR1" });
    m = setModalCase(m, null, { id: "M_CR", modes: 4, stiffness_from: "CR1" });
    const r: Results = {
      title: "",
      units: m.units,
      notes: ["Warning: cracked case CR1 did not converge in 20 analyses (tolerance 0.0001): its results are from analysis 20"],
      cases: [
        { id: "CR1", displacements: [], reactions: [], frames: [] },
        { id: "L1", displacements: [], reactions: [], frames: [] },
        { id: "DEAD", displacements: [], reactions: [], frames: [] },
      ],
      modal: { id: "M_BASE", modes: [], masses: [], free_mass: [0, 0, 0], centre_of_mass: [0, 0, 0] },
      other_modal: [{ id: "M_CR", modes: [], masses: [], free_mass: [0, 0, 0], centre_of_mass: [0, 0, 0] }],
    } as unknown as Results;
    expect(caseStatus(m, r, "CR1")).toEqual({ kind: "notConverged" });
    expect(caseStatus(m, r, "L1")).toEqual({ kind: "notConverged" });
    expect(caseStatus(m, r, "M_CR")).toEqual({ kind: "notConverged" });
    expect(caseStatus(m, r, "DEAD")).toEqual({ kind: "finished" });
    expect(statusText(caseStatus(m, r, "L1"))).toBe(statusText(caseStatus(m, r, "CR1")));
  });
});
