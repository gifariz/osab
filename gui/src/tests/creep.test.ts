import { describe, expect, it } from "vitest";
import { assignArea, upsertAreaSection } from "../model/areaOps";
import { creepPhi, isTimeEffectsWarning, modulusAtAge, shrinkageStrain } from "../model/creep";
import { fromKnM, toKnM } from "../model/fileUnits";
import { fileFormat, normalizeModel, usesFormat5, withFileFormat } from "../model/io/normalize";
import { setLoadCase, upsertMaterial, upsertSection } from "../model/ops";
import { stepTimeUnit } from "../model/pushoverCurve";
import type { Model, StepTable } from "../model/types";
import { stageOptionLabel, stageStepLabel } from "../scene/stageLabels";
import { buildStageCaseSpec, initialStageFormState } from "../ui/dialogs/StageCaseForm";
import { readCreepReinforcement } from "../ui/dialogs/AreaDialogs";
import { buildMaterialFromForm, initialMaterialTimeState, readSectionTimeFields, sampleTimeCurve } from "../ui/dialogs/DefineDialogs";
import { unitFormat } from "../units/format";

function makeBaseModel(): Model {
  return normalizeModel({
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "CONC", type: "concrete", E: 30e6, nu: 0.2, fc: 30e3, weight: 24 }],
    sections: [{ id: "COL", A: 0.16, I22: 0.002133, I33: 0.002133, J: 0.0036 }],
    area_sections: [{ id: "W1", type: "shell-thin", material: "CONC", thickness: 0.25 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
      { id: "3", x: 3, y: 0, z: 0 },
      { id: "4", x: 3, y: 0, z: 3 },
    ],
    supports: [
      { node: "1", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
      { node: "3", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
    ],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "CONC", section: "COL" }],
    areas: [{ id: "A1", nodes: ["1", "3", "4", "2"], section: "W1" }],
    groups: [{ id: "G1", frames: ["C1"], areas: ["A1"] }],
    load_patterns: [{ id: "DL", type: "dead", self_weight: 1 }],
    load_cases: [{ id: "DEAD", loads: [{ pattern: "DL", scale: 1 }] }],
    load_combinations: [],
  });
}

describe("S5 time effects — T1 types, file units, and format 5", () => {
  it("open, save, and change of units (kip/in and back) preserve all S5 fields", () => {
    const raw: Record<string, unknown> = {
      version: 5,
      units: { force: "kN", length: "m" },
      materials: [
        {
          id: "CONC",
          type: "concrete",
          E: 30e6,
          nu: 0.2,
          fc: 30e3,
          weight: 24,
          time: {
            code: "ceb-fip-90",
            aging: true,
            creep: true,
            shrinkage: true,
            humidity: 0.65,
            shrinkage_start: 7,
            cement_s: 0.2,
            shrinkage_coefficient: 8,
          },
        },
      ],
      sections: [
        {
          id: "COL",
          A: 0.16,
          I22: 0.002133,
          I33: 0.002133,
          J: 0.0036,
          notional_size: 0.2,
          reinforcement: { area: 0.0032, E: 200e6 },
        },
      ],
      area_sections: [
        {
          id: "W1",
          type: "shell-thin",
          material: "CONC",
          thickness: 0.25,
          creep_reinforcement: { vertical: 0.004, horizontal: 0.003, E: 200e6 },
        },
      ],
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 0, y: 0, z: 3 },
        { id: "3", x: 3, y: 0, z: 0 },
        { id: "4", x: 3, y: 0, z: 3 },
      ],
      supports: [
        { node: "1", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
        { node: "3", restrained: ["ux", "uy", "uz", "rx", "ry", "rz"] },
      ],
      frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "CONC", section: "COL" }],
      areas: [
        {
          id: "A1",
          nodes: ["1", "3", "4", "2"],
          section: "W1",
          creep_reinforcement: { vertical: 0.005, horizontal: 0.0025, E: 210e6 },
        },
      ],
      groups: [{ id: "G1", frames: ["C1"], areas: ["A1"] }],
      load_patterns: [{ id: "DL", type: "dead", self_weight: 1 }],
      load_cases: [
        {
          id: "BUILD",
          loads: [],
          nonlinear: {
            save_stages: "each",
            time_effects: true,
            time_steps: 10,
            time_grid: "equal",
            frame_creep: "end_forces",
            stages: [
              { name: "S1", days: 30, add: [{ group: "G1", age: 28 }], loads: [{ pattern: "DL", on: "added" }] },
              { name: "S2", days: 970 },
            ],
          },
        },
      ],
      load_combinations: [],
    };

    const m1 = normalizeModel(raw);
    expect(fileFormat(m1)).toBe(5);
    const saved1 = JSON.stringify(withFileFormat(m1));
    const m2 = normalizeModel(JSON.parse(saved1));
    expect(JSON.parse(JSON.stringify(withFileFormat(m2)))).toEqual(JSON.parse(saved1));

    // Convert kN/m -> kip/in -> kN/m and verify every S5 field round-trips.
    const inKipIn = fromKnM(withFileFormat(m1), "kip", "in") as Record<string, unknown>;
    const backRaw = toKnM(inKipIn).model as Record<string, unknown>;
    const mBack = normalizeModel(backRaw);

    expect(mBack.materials[0].time).toEqual(m1.materials[0].time);
    expect(mBack.sections[0].notional_size).toBeCloseTo(0.2, 10);
    expect(mBack.sections[0].reinforcement?.area).toBeCloseTo(0.0032, 10);
    expect(mBack.sections[0].reinforcement?.E).toBeCloseTo(200e6, 4);
    expect(mBack.area_sections[0].creep_reinforcement?.vertical).toBeCloseTo(0.004, 12);
    expect(mBack.area_sections[0].creep_reinforcement?.horizontal).toBeCloseTo(0.003, 12);
    expect(mBack.area_sections[0].creep_reinforcement?.E).toBeCloseTo(200e6, 4);
    expect(mBack.areas[0].creep_reinforcement?.vertical).toBeCloseTo(0.005, 12);
    expect(mBack.areas[0].creep_reinforcement?.horizontal).toBeCloseTo(0.0025, 12);
    expect(mBack.areas[0].creep_reinforcement?.E).toBeCloseTo(210e6, 4);
    expect(mBack.load_cases[0].nonlinear?.time_effects).toBe(true);
    expect(mBack.load_cases[0].nonlinear?.time_steps).toBe(10);
    expect(mBack.load_cases[0].nonlinear?.time_grid).toBe("equal");
    expect(mBack.load_cases[0].nonlinear?.frame_creep).toBe("end_forces");
    expect(mBack.load_cases[0].nonlinear?.stages?.[0].add?.[0].age).toBe(28);
  });

  it("each S5 field individually triggers usesFormat5", () => {
    const base = makeBaseModel();
    expect(usesFormat5(base)).toBe(false);

    const mTime = structuredClone(base);
    mTime.materials[0].time = { code: "ceb-fip-2010", creep: true };
    expect(usesFormat5(mTime)).toBe(true);

    const mH0 = structuredClone(base);
    mH0.sections[0].notional_size = 0.2;
    expect(usesFormat5(mH0)).toBe(true);

    const mReinf = structuredClone(base);
    mReinf.sections[0].reinforcement = { area: 0.002 };
    expect(usesFormat5(mReinf)).toBe(true);

    const mSecCreep = structuredClone(base);
    mSecCreep.area_sections[0].creep_reinforcement = { vertical: 0.003 };
    expect(usesFormat5(mSecCreep)).toBe(true);

    const mAreaCreep = structuredClone(base);
    mAreaCreep.areas[0].creep_reinforcement = { horizontal: 0.003 };
    expect(usesFormat5(mAreaCreep)).toBe(true);

    for (const patch of [
      { time_effects: true },
      { time_steps: 5 },
      { time_grid: "equal" as const },
      { frame_creep: "end_forces" as const },
    ]) {
      const mCase = structuredClone(base);
      mCase.load_cases[0].nonlinear = { ...patch };
      expect(usesFormat5(mCase)).toBe(true);
    }
  });
});

describe("S5 time effects — T2 nothing is lost at Apply", () => {
  it("upsertMaterial, upsertSection, upsertAreaSection, and buildStageCaseSpec keep S5 fields when form does not pass them", () => {
    const m = makeBaseModel();
    m.materials[0].time = { code: "ceb-fip-90", aging: true, creep: true, shrinkage: true, humidity: 0.6, shrinkage_start: 5, cement_s: 0.25, shrinkage_coefficient: 5 };
    m.sections[0].notional_size = 0.25;
    m.sections[0].reinforcement = { area: 0.002, E: 200e6 };
    m.area_sections[0].creep_reinforcement = { vertical: 0.004, horizontal: 0.003, E: 200e6 };
    m.load_cases = [
      {
        id: "BUILD",
        loads: [],
        nonlinear: {
          save_stages: "each",
          time_effects: true,
          time_steps: 6,
          time_grid: "equal",
          frame_creep: "end_forces",
          stages: [
            { name: "S1", days: 30, add: [{ group: "G1", age: 14 }], loads: [{ pattern: "DL", on: "added" }] },
          ],
        },
      },
    ];

    const mMat = upsertMaterial(m, "CONC", { id: "CONC", type: "concrete", E: 31e6, nu: 0.2, fc: 30e3, weight: 24 });
    expect(mMat.materials[0].time).toEqual(m.materials[0].time);

    const mSec = upsertSection(m, "COL", { id: "COL", A: 0.16, I22: 0.002133, I33: 0.002133, J: 0.0036 });
    expect(mSec.sections[0].notional_size).toBe(0.25);
    expect(mSec.sections[0].reinforcement).toEqual({ area: 0.002, E: 200e6 });

    const mAreaSec = upsertAreaSection(m, "W1", { id: "W1", type: "shell-thin", material: "CONC", thickness: 0.3, property_type: "wall" });
    expect(mAreaSec.area_sections[0].creep_reinforcement).toEqual({ vertical: 0.004, horizontal: 0.003, E: 200e6 });

    const st = initialStageFormState(m, m.load_cases[0]);
    const built = buildStageCaseSpec(st, m.load_cases[0]);
    expect("spec" in built).toBe(true);
    if ("spec" in built) {
      expect(built.spec.nonlinear?.time_effects).toBe(true);
      expect(built.spec.nonlinear?.time_steps).toBe(6);
      expect(built.spec.nonlinear?.time_grid).toBe("equal");
      expect(built.spec.nonlinear?.frame_creep).toBe("end_forces");
      expect(built.spec.nonlinear?.stages?.[0].add?.[0].age).toBe(14);
    }
  });
});

describe("S5 time effects — T3 stage Add age", () => {
  it("writes positive age, omits empty or 0, and rejects negative age", () => {
    const m = makeBaseModel();
    const st = initialStageFormState(m);
    st.id = "BUILD";
    st.stages[0].add = [
      { group: "G1", age: "28" },
      { group: "G1", age: "" },
      { group: "G1", age: "0" },
    ];
    const ok = buildStageCaseSpec(st);
    expect("spec" in ok).toBe(true);
    if ("spec" in ok) {
      expect(ok.spec.nonlinear?.stages?.[0].add).toEqual([
        { group: "G1", age: 28 },
        { group: "G1" },
        { group: "G1" },
      ]);
    }

    st.stages[0].add = [{ group: "G1", age: "-1" }];
    const bad = buildStageCaseSpec(st);
    expect("formError" in bad).toBe(true);
  });
});

describe("S5 time effects — T4 staged form Time effects group", () => {
  it("writes time_effects and time_steps, omits defaults, refuses 0/2/missing, and clears all four when off", () => {
    const m = makeBaseModel();
    const st = initialStageFormState(m);
    st.id = "BUILD";
    st.timeEffects = true;

    // Missing, 0, and 2 are refused.
    for (const badSteps of ["", "0", "2", "-1", "3.5"]) {
      st.timeSteps = badSteps;
      const res = buildStageCaseSpec(st);
      expect("formError" in res).toBe(true);
      if ("formError" in res) expect(res.formError).toContain("must be 1, or 3 and more");
    }

    // 1 and 3+ are accepted; defaults ("growing", "consistent") are omitted.
    st.timeSteps = "1";
    st.timeGrid = "growing";
    st.frameCreep = "consistent";
    const ok1 = buildStageCaseSpec(st);
    expect("spec" in ok1).toBe(true);
    if ("spec" in ok1) {
      expect(ok1.spec.nonlinear?.time_effects).toBe(true);
      expect(ok1.spec.nonlinear?.time_steps).toBe(1);
      expect("time_grid" in (ok1.spec.nonlinear ?? {})).toBe(false);
      expect("frame_creep" in (ok1.spec.nonlinear ?? {})).toBe(false);
    }

    // Non-defaults ("equal", "end_forces") are written.
    st.timeSteps = "10";
    st.timeGrid = "equal";
    st.frameCreep = "end_forces";
    const ok2 = buildStageCaseSpec(st);
    expect("spec" in ok2).toBe(true);
    if ("spec" in ok2) {
      expect(ok2.spec.nonlinear?.time_effects).toBe(true);
      expect(ok2.spec.nonlinear?.time_steps).toBe(10);
      expect(ok2.spec.nonlinear?.time_grid).toBe("equal");
      expect(ok2.spec.nonlinear?.frame_creep).toBe("end_forces");
    }

    // Turning timeEffects off removes all four fields even when editing an existing case that had them.
    const existing = {
      id: "BUILD",
      loads: [],
      nonlinear: {
        stages: [{ name: "S1", days: 30 }],
        time_effects: true,
        time_steps: 10,
        time_grid: "equal" as const,
        frame_creep: "end_forces" as const,
      },
    };
    const stOff = initialStageFormState(m, existing);
    stOff.timeEffects = false;
    const offRes = buildStageCaseSpec(stOff, existing);
    expect("spec" in offRes).toBe(true);
    if ("spec" in offRes) {
      const nl = offRes.spec.nonlinear ?? {};
      expect("time_effects" in nl).toBe(false);
      expect("time_steps" in nl).toBe(false);
      expect("time_grid" in nl).toBe(false);
      expect("frame_creep" in nl).toBe(false);
    }
  });
});

describe("S5 time effects — T5 checks at Apply", () => {
  it("refuses time effects without stages, invalid time_steps, age 0 with aging or ceb-fip-2010, missing fc, and missing notional_size; allows not-built-yet choices", () => {
    const base = makeBaseModel();
    base.materials[0].time = { code: "ceb-fip-90", aging: true, creep: true, shrinkage: true };
    base.sections[0].notional_size = 0.2;

    // 1. Time effects without stages.
    expect(() =>
      setLoadCase(base, null, {
        id: "NO_STAGES",
        loads: [{ pattern: "DL", scale: 1 }],
        nonlinear: { time_effects: true, time_steps: 5 },
      }),
    ).toThrow("err.timeEffectsNeedStages");

    // 2. Missing, 0, or 2 time_steps.
    for (const badTs of [undefined, 0, 2]) {
      expect(() =>
        setLoadCase(base, null, {
          id: "BAD_TS",
          loads: [],
          nonlinear: {
            stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 28 }] }],
            time_effects: true,
            ...(badTs !== undefined ? { time_steps: badTs } : {}),
          },
        }),
      ).toThrow("err.timeStepsInvalid");
    }

    // 3. Age 0 with strength gain (aging).
    expect(() =>
      setLoadCase(base, null, {
        id: "AGE0_AGING",
        loads: [],
        nonlinear: {
          stages: [{ name: "S1", days: 30, add: [{ group: "G1" }] }],
          time_effects: true,
          time_steps: 5,
        },
      }),
    ).toThrow("err.timeAgeZero");

    // 4. Age 0 with ceb-fip-2010 (even without aging).
    const m2010 = structuredClone(base);
    m2010.materials[0].time = { code: "ceb-fip-2010", creep: true };
    expect(() =>
      setLoadCase(m2010, null, {
        id: "AGE0_2010",
        loads: [],
        nonlinear: {
          stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 0 }] }],
          time_effects: true,
          time_steps: 5,
        },
      }),
    ).toThrow("err.timeAgeZero");

    // 5. Creep or shrinkage without fc > 0.
    const mNoFc = structuredClone(base);
    delete mNoFc.materials[0].fc;
    expect(() =>
      setLoadCase(mNoFc, null, {
        id: "NO_FC",
        loads: [],
        nonlinear: {
          stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 28 }] }],
          time_effects: true,
          time_steps: 5,
        },
      }),
    ).toThrow("err.timeNeedsFc");

    // 6. Creep or shrinkage in a frame section without notional_size and without rect/circle shape.
    const mNoH0 = structuredClone(base);
    delete mNoH0.sections[0].notional_size;
    expect(() =>
      setLoadCase(mNoH0, null, {
        id: "NO_H0",
        loads: [],
        nonlinear: {
          stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 28 }] }],
          time_effects: true,
          time_steps: 5,
        },
      }),
    ).toThrow("err.timeNeedsNotionalSize");

    // Rectangle shape supplies notional_size automatically.
    const mRect = structuredClone(mNoH0);
    mRect.sections[0].shape = { type: "rectangle", depth: 0.4, width: 0.4 };
    expect(() =>
      setLoadCase(mRect, null, {
        id: "RECT_OK",
        loads: [],
        nonlinear: {
          stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 28 }] }],
          time_effects: true,
          time_steps: 5,
        },
      }),
    ).not.toThrow();

    // 7. "Does not take yet" choices are NOT refused by the app (end_forces, P-Delta, continue_from).
    const withPrev = setLoadCase(base, null, {
      id: "PREV",
      loads: [{ pattern: "DL", scale: 1 }],
      nonlinear: {},
    });
    expect(() =>
      setLoadCase(withPrev, null, {
        id: "FUTURE_OK",
        loads: [],
        nonlinear: {
          continue_from: "PREV",
          geometry: "p-delta",
          stages: [{ name: "S1", days: 30, add: [{ group: "G1", age: 28 }] }],
          time_effects: true,
          time_steps: 5,
          frame_creep: "end_forces",
        },
      }),
    ).not.toThrow();
  });
});

describe("S5 time effects — T6 material form Time properties (first half)", () => {
  it("converts humidity % to fraction, omits defaults, strips time when off or non-concrete", () => {
    const t0 = initialMaterialTimeState();
    expect(t0.enabled).toBe(false);
    expect(t0.humidityPct).toBe("50");
    expect(t0.shrinkageStart).toBe("0");

    const built = buildMaterialFromForm({
      id: "C30",
      type: "concrete",
      E: 30e6,
      mode: "nu",
      v: 0.2,
      weight: 24,
      strengths: { fc: 30e3 },
      time: {
        enabled: true,
        code: "ceb-fip-2010",
        aging: true,
        creep: true,
        shrinkage: true,
        humidityPct: "70",
        shrinkageStart: "7",
        cementS: "0.25",
        shrinkageCoeff: "5",
      },
    });
    expect(built.ok).toBe(true);
    if (built.ok) {
      expect(built.material.time).toEqual({
        code: "ceb-fip-2010",
        aging: true,
        creep: true,
        shrinkage: true,
        humidity: 0.7,
        shrinkage_start: 7,
      });
    }

    // Defaults (50%, 0 days) are omitted.
    const defBuilt = buildMaterialFromForm({
      id: "C30",
      type: "concrete",
      E: 30e6,
      mode: "nu",
      v: 0.2,
      weight: 24,
      strengths: { fc: 30e3 },
      time: {
        enabled: true,
        code: "ceb-fip-90",
        aging: false,
        creep: true,
        shrinkage: false,
        humidityPct: "50",
        shrinkageStart: "0",
        cementS: "0.25",
        shrinkageCoeff: "5",
      },
    });
    expect(defBuilt.ok).toBe(true);
    if (defBuilt.ok) {
      expect(defBuilt.material.time).toEqual({ code: "ceb-fip-90", creep: true });
    }

    // Steel drops time even if enabled is true.
    const steelBuilt = buildMaterialFromForm({
      id: "S355",
      type: "steel",
      E: 200e6,
      mode: "nu",
      v: 0.3,
      weight: 78.5,
      strengths: { fy: 355e3 },
      time: { ...t0, enabled: true, creep: true },
    });
    expect(steelBuilt.ok).toBe(true);
    if (steelBuilt.ok) expect(steelBuilt.material.time).toBeUndefined();
  });
});

describe("S5 time effects — T7 material form Time properties (second half)", () => {
  it("writes cement_s for both codes and shrinkage_coefficient for ceb-fip-90 only, omits defaults, and validates humidity 0..100", () => {
    const baseInput = {
      id: "C30",
      type: "concrete" as const,
      E: 30e6,
      mode: "nu" as const,
      v: 0.2,
      weight: 24,
      strengths: { fc: 30e3 },
      time: {
        enabled: true,
        code: "ceb-fip-90" as const,
        aging: true,
        creep: true,
        shrinkage: true,
        humidityPct: "65",
        shrinkageStart: "3",
        cementS: "0.2",
        shrinkageCoeff: "8",
      },
    };
    const ok90 = buildMaterialFromForm(baseInput);
    expect(ok90.ok).toBe(true);
    if (ok90.ok) {
      expect(ok90.material.time?.cement_s).toBe(0.2);
      expect(ok90.material.time?.shrinkage_coefficient).toBe(8);
    }

    // Strength gain follows cement_s under ceb-fip-2010 too; shrinkage_coefficient is not used there.
    const ok2010 = buildMaterialFromForm({ ...baseInput, time: { ...baseInput.time, code: "ceb-fip-2010" } });
    expect(ok2010.ok).toBe(true);
    if (ok2010.ok) {
      expect(ok2010.material.time?.cement_s).toBe(0.2);
      expect("shrinkage_coefficient" in (ok2010.material.time ?? {})).toBe(false);
    }

    // Humidity outside 0..100 is refused.
    for (const badH of ["-1", "101"]) {
      const bad = buildMaterialFromForm({ ...baseInput, time: { ...baseInput.time, humidityPct: badH } });
      expect(bad.ok).toBe(false);
    }
    // cement_s <= 0 and shrinkage_coefficient < 0 are refused.
    expect(buildMaterialFromForm({ ...baseInput, time: { ...baseInput.time, cementS: "0" } }).ok).toBe(false);
    expect(buildMaterialFromForm({ ...baseInput, time: { ...baseInput.time, shrinkageCoeff: "-1" } }).ok).toBe(false);
  });
});

describe("S5 time effects — T8 concrete time laws (gui/src/model/creep.ts)", () => {
  it("matches solver/src/time/laws.rs concrete_laws for E(t), phi(t, t0), and eps_sh(t)", () => {
    const near = (x: number, y: number) => {
      expect(Math.abs(x - y)).toBeLessThanOrEqual(1e-12 * Math.max(Math.abs(y), 1e-15));
    };

    // E(t) at eight ages with s = 0.25, plus t = 7 with s = 0.38.
    const ages: [number, number, number?][] = [
      [1, 17.544834110367503],
      [3, 23.203800357015572],
      [7, 26.474907077537857],
      [14, 28.48622640344379],
      [28, 30],
      [56, 31.118703402989194],
      [120, 32.002583861751355],
      [365, 32.837663807473205],
      [7, 24.80877401830087, 0.38],
    ];
    for (const [t, y, cementS] of ages) {
      near(
        modulusAtAge(30, { code: "ceb-fip-90", aging: true, ...(cementS !== undefined ? { cement_s: cementS } : {}) }, t),
        y,
      );
    }

    const codes = ["ceb-fip-90", "ceb-fip-2010"] as const;
    for (let i = 0; i < codes.length; i++) {
      const code = codes[i];
      const phiCases: [number, number, number, number, number, [number, number]][] = [
        [1028, 28, 150, 38, 0.5, [2.3040780901901523, 2.0255340241409163]],
        [1028, 28, 250, 38, 0.5, [2.067419592978483, 1.8375299690554936]],
        [10028, 3, 900, 48, 0.8, [2.08431874942309, 1.9291796796775689]],
        [58, 28, 150, 38, 0.5, [1.1098898668071098, 0.9634912490049485]],
      ];
      for (const [t, t0, hMm, fcmMpa, humidity, w] of phiCases) {
        const input = { time: { code, creep: true, humidity }, hMm, fcmMpa };
        near(creepPhi(input, t, t0), w[i]);
        near(creepPhi(input, t0, t0), 0);
      }

      const shCases: [number, number, number, number, number, [number, number]][] = [
        [1028, 0, 150, 38, 0.5, [-0.00042863484407823515, -0.0004923476323586893]],
        [400, 7, 900, 48, 0.8, [-3.2725287602295545e-5, -0.0001233076885719844]],
        [400, 7, 300, 38, 0.99, [3.4970351540634085e-5, -2.9507199516410345e-5]],
        [5, 7, 300, 38, 0.5, [0, -2.3632450106409315e-5]],
      ];
      for (const [t, shrinkage_start, hMm, fcmMpa, humidity, w] of shCases) {
        const input = { time: { code, shrinkage: true, humidity, shrinkage_start }, hMm, fcmMpa };
        near(shrinkageStrain(input, t), w[i]);
      }
    }
  });
});

describe("S5 time effects — T9 material time plot sampling", () => {
  it("samples log-spaced curves for creep, shrinkage, and modulus", () => {
    const time = { code: "ceb-fip-90" as const, aging: true, creep: true, shrinkage: true, humidity: 0.5 };
    const creep = sampleTimeCurve("creep", time, 30e6, 30e3, 150, 28);
    expect(creep.length).toBe(81);
    expect(creep[0][0]).toBeCloseTo(28, 6);
    expect(creep[0][1]).toBe(0);
    expect(creep[creep.length - 1][1]).toBeGreaterThan(2);

    const sh = sampleTimeCurve("shrinkage", time, 30e6, 30e3, 150, 28);
    expect(sh[0][0]).toBeCloseTo(1, 6);
    expect(sh[sh.length - 1][1]).toBeLessThan(-400);

    const mod = sampleTimeCurve("modulus", time, 30, 30e3, 150, 28);
    expect(mod[0][1]).toBeCloseTo(17.5448, 3);
    expect(mod[mod.length - 1][1]).toBeGreaterThan(32);
  });
});

describe("S5 time effects — T10 frame section Notional size and Bars for creep", () => {
  it("parses notional_size and reinforcement (area, E), allows area 0, omits blanks, and validates bounds", () => {
    const U = unitFormat("SI");
    const blank = readSectionTimeFields("", "", "", U, 0.16);
    expect(blank).toEqual({ ok: true, notional_size: undefined, reinforcement: undefined });

    const zeroBars = readSectionTimeFields("200", "0", "", U, 0.16);
    expect(zeroBars.ok).toBe(true);
    if (zeroBars.ok) {
      expect(zeroBars.notional_size).toBeCloseTo(0.2, 10);
      expect(zeroBars.reinforcement).toEqual({ area: 0 });
    }

    const withBars = readSectionTimeFields("200", "16", "200000", U, 0.16);
    expect(withBars.ok).toBe(true);
    if (withBars.ok) {
      expect(withBars.notional_size).toBeCloseTo(0.2, 10);
      expect(withBars.reinforcement?.area).toBeCloseTo(0.0016, 10);
      expect(withBars.reinforcement?.E).toBeCloseTo(200e6, 4);
    }

    expect(readSectionTimeFields("0", "", "", U, 0.16).ok).toBe(false);
    expect(readSectionTimeFields("", "-1", "", U, 0.16).ok).toBe(false);
    expect(readSectionTimeFields("", "1600", "", U, 0.16).ok).toBe(false); // area >= sectionArea
    expect(readSectionTimeFields("", "", "0", U, 0.16).ok).toBe(false);
  });
});

describe("S5 time effects — T11 wall creep_reinforcement (area section and area assign)", () => {
  it("parses ratios >= 0 and modulus > 0, omits blanks, and assigns/clears creep_reinforcement on areas", () => {
    const U = unitFormat("SI");
    expect(readCreepReinforcement("", "", "", U)).toEqual({ ok: true, value: undefined });

    const ok = readCreepReinforcement("0.004", "0", "200000", U);
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      expect(ok.value?.vertical).toBe(0.004);
      expect(ok.value?.horizontal).toBe(0);
      expect(ok.value?.E).toBeCloseTo(200e6, 4);
    }

    expect(readCreepReinforcement("-0.001", "", "", U).ok).toBe(false);
    expect(readCreepReinforcement("", "-0.001", "", U).ok).toBe(false);
    expect(readCreepReinforcement("", "", "0", U).ok).toBe(false);

    const m = makeBaseModel();
    const mAssigned = assignArea(m, ["A1"], { creep_reinforcement: { vertical: 0.005, horizontal: 0.003 } });
    expect(mAssigned.areas[0].creep_reinforcement).toEqual({ vertical: 0.005, horizontal: 0.003 });
    const mCleared = assignArea(mAssigned, ["A1"], { creep_reinforcement: null });
    expect("creep_reinforcement" in mCleared.areas[0]).toBe(false);
  });
});

describe("S5 time effects — T12 stage labels and days plot axis", () => {
  it("formats stage picker and step labels as 'L3, day 90' from row.time and selects days axis for staged plots", () => {
    const table: StepTable = {
      coordinate: "stage",
      stages: ["L1", "L2", "L3"],
      rows: [
        { number: 1, stage: 1, substep: 1, level: 1, time: 0, flags: 1 },
        { number: 2, stage: 1, substep: 2, level: 1, time: 10, flags: 1 },
        { number: 3, stage: 1, substep: 3, level: 1, time: 30, flags: 1 },
        { number: 4, stage: 2, substep: 1, level: 1, time: 60, flags: 1 },
        { number: 5, stage: 3, substep: 1, level: 1, time: 90, flags: 1 },
      ],
    };
    expect(stageOptionLabel({ caseId: "BUILD", table, stageNum: 1 })).toBe("L1, day 30");
    expect(stageOptionLabel({ caseId: "BUILD", table, stageNum: 3 })).toBe("L3, day 90");
    expect(stageStepLabel({ caseId: "BUILD", table, stepNumber: 1 })).toBe("L1, day 0, step 1 of 3");
    expect(stageStepLabel({ caseId: "BUILD", table, stepNumber: 2 })).toBe("L1, day 10, step 2 of 3");
    expect(stageStepLabel({ caseId: "BUILD", table, stepNumber: 5 })).toBe("L3, day 90");

    expect(stepTimeUnit([table])).toBe("days");
    expect(stepTimeUnit([{ coordinate: "time", rows: [] }])).toBe("seconds");
    expect(stepTimeUnit([null])).toBe("seconds");
  });
});

describe("S5 time effects — T13 run notes and warnings", () => {
  it("flags the age-0 warning and the moved-by-more-than-a-fifth warning, leaving informational notes unmarked", () => {
    expect(
      isTimeEffectsWarning(
        "Warning: staged case BUILD: 3 frames come in at an age of 0 days (stage S1): concrete loaded then creeps many times more than at 28 days: give their age",
      ),
    ).toBe(true);
    expect(
      isTimeEffectsWarning(
        "Staged case BUILD: in 2 time steps the forces of 4 frames moved by more than a fifth in one step (the most: frame C1, stage S2, 0.35): take more time_steps, or split the days over several stages, the short ones first",
      ),
    ).toBe(true);
    expect(isTimeEffectsWarning("Staged case BUILD: 1 % of bars assumed for creep in column C1")).toBe(false);
    expect(isTimeEffectsWarning("Staged case BUILD: bars are not counted for creep in beams: B1")).toBe(false);
    expect(
      isTimeEffectsWarning(
        "Staged case BUILD: walls and slabs do not creep, shrink or gain strength in this version (material CONC): the shortening of columns against walls is overstated",
      ),
    ).toBe(false);
  });
});

describe("S5 time effects: turning a group off clears it, a hidden one stays", () => {
  const curve = { points: [[-0.002, -30e3], [0, 0], [0.001, 10]] as [number, number][], hysteresis: "concrete" as const };
  const off = { ...initialMaterialTimeState(), enabled: false };

  it("clears a material's time properties and curve through Apply, and keeps the time of a material that is not concrete", () => {
    const m = makeBaseModel();
    m.materials[0].time = { code: "ceb-fip-2010", creep: true, cement_s: 0.38 };
    m.materials[0].nonlinear = curve;
    const input = { id: "CONC", type: "concrete" as const, E: 30e6, mode: "nu" as const, v: 0.2, weight: 24, strengths: { fc: 30e3 }, time: off };
    const cleared = buildMaterialFromForm(input, m.materials[0]);
    if (!cleared.ok) throw new Error(cleared.error);
    const saved = upsertMaterial(m, "CONC", cleared.material).materials[0];
    expect("time" in saved).toBe(false);
    expect("nonlinear" in saved).toBe(false);

    m.materials[0].type = "other";
    const other = buildMaterialFromForm({ ...input, type: "other", strengths: {} }, m.materials[0]);
    if (!other.ok) throw new Error(other.error);
    expect(upsertMaterial(m, "CONC", other.material).materials[0].time).toEqual({ code: "ceb-fip-2010", creep: true, cement_s: 0.38 });
  });

  it("clears the four time fields of a case in the model", () => {
    const stages = [{ name: "S1", days: 30, add: [{ group: "G1", age: 14 }] }];
    const m = makeBaseModel();
    m.load_cases = [{ id: "BUILD", loads: [], nonlinear: { time_effects: true, time_steps: 4, time_grid: "equal", frame_creep: "end_forces", stages } }];
    const built = buildStageCaseSpec({ ...initialStageFormState(m, m.load_cases[0]), timeEffects: false }, m.load_cases[0]);
    if (!("spec" in built)) throw new Error(built.formError);
    const nl = setLoadCase(m, "BUILD", built.spec).load_cases[0].nonlinear!;
    for (const k of ["time_effects", "time_steps", "time_grid", "frame_creep"]) expect(k in nl).toBe(false);
  });
});
