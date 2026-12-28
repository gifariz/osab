// The pushover fields in the app (the format: docs/MODEL_FORMAT.md,
// solver/tests/pushover_format.rs): the multilinear elastic link law, a nonlinear case's displacement control and
// saved steps read and written as the file gives them (format 3), read from files in other units, edited through
// `linkProperty.set` and `loadCase.set` with the solver's checks, monitors renamed into the control, the model
// check, and combinations refused for a case with steps.

import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { checkModel } from "../model/check";
import { EditError, fileFormat, normalizeModel, type LoadCaseSpec } from "../model/ops";
import type { LinkProperty, Model } from "../model/types";

/** The solver's test model (solver/tests/pushover_format.rs), its loads with their scale written. */
const raw = () => ({
  version: 3,
  units: { force: "kN", length: "m" },
  materials: [{ id: "S", E: 200e6, nu: 0.3 }],
  sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
  nodes: [
    { id: "A", x: 0, y: 0, z: 0 },
    { id: "B", x: 1, y: 0, z: 0 },
    { id: "C", x: 2, y: 0, z: 0 },
  ],
  frames: [{ id: "F", type: "frame", nodes: ["A", "B"], material: "S", section: "R" }],
  supports: [{ node: "A", fix: "fixed" }],
  links: [{ id: "L", type: "linear", nodes: ["B", "C"], property: "ML" }],
  link_properties: [
    {
      id: "ML",
      stiffness: { U1: 4000 },
      nonlinear: { U1: { law: "multilinear", points: [[-0.04, -70], [-0.01, -15], [0, 0], [0.01, 20], [0.02, 30], [0.04, 60]] } },
    },
  ],
  monitors: [
    { id: "tip", joint: "C", dof: "UX" },
    { id: "base", base: "FX" },
  ],
  load_patterns: [{ id: "P", type: "other", node_loads: [{ node: "C", fx: 100 }] }],
  load_cases: [
    { id: "UP", loads: [{ pattern: "P", scale: 1 }], nonlinear: { save: { min_steps: 16, max_steps: 60 } } },
    {
      id: "PUSH",
      loads: [{ pattern: "P", scale: 1 }],
      nonlinear: { control: { type: "displacement", joint: "C", dof: "UX", target: 0.03 }, save: { min_steps: 4, max_steps: 30, positive_only: true } },
    },
    { id: "CONJ", loads: [{ pattern: "P", scale: 1 }], nonlinear: { control: { type: "conjugate", monitor: "tip", target: 0.03 } } },
  ],
});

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

const caseSpec = (m: Model, id: string, nonlinear: LoadCaseSpec["nonlinear"]): LoadCaseSpec => ({ ...m.load_cases.find((c) => c.id === id)!, nonlinear, stiffness_from: null, stiffness: null });

describe("the pushover fields are read and written as the file gives them", () => {
  it("keeps the law, the control and the saving exactly, in file format 3", () => {
    const r = raw();
    const m = normalizeModel(r);
    expect(m.link_properties![0].nonlinear).toEqual(r.link_properties[0].nonlinear);
    expect(m.load_cases.map((c) => c.nonlinear)).toEqual(r.load_cases.map((c) => c.nonlinear));
    expect(fileFormat(m)).toBe(3);
    expect(normalizeModel(JSON.parse(JSON.stringify(m))).load_cases).toEqual(m.load_cases);
  });

  it("a law, a control or a saving alone needs format 3; a gap alone stays format 2", () => {
    const base = normalizeModel({ ...raw(), monitors: undefined, load_cases: [{ id: "G", loads: [{ pattern: "P", scale: 1 }], nonlinear: {} }] });
    expect(fileFormat(base)).toBe(3);
    const gap = { ...base, link_properties: [{ id: "ML", stiffness: { U1: 4000 }, nonlinear: { U1: { law: "gap" as const, stiffness: 9000 } } }] };
    expect(fileFormat(gap)).toBe(2);
    expect(fileFormat({ ...gap, load_cases: [{ ...gap.load_cases[0], nonlinear: { save: { min_steps: 10, max_steps: 100 } } }] })).toBe(3);
    expect(fileFormat({ ...gap, load_cases: [{ ...gap.load_cases[0], nonlinear: { control: { type: "displacement", joint: "C", dof: "UX", target: 1 } } }] })).toBe(3);
  });

  it("a file in N and mm: the points' deformations and forces and a length target are converted, a rotation target is not", () => {
    const r = raw();
    const mm = {
      ...r,
      units: { force: "N", length: "mm" },
      link_properties: [{ ...r.link_properties[0], stiffness: { U1: 4 }, nonlinear: { U1: { law: "multilinear", points: [[-40, -70000], [0, 0], [10, 20000]] } } }],
      load_cases: [
        { id: "PUSH", loads: [{ pattern: "P", scale: 1 }], nonlinear: { control: { type: "displacement", joint: "C", dof: "UX", target: 30 } } },
        { id: "TWIST", loads: [{ pattern: "P", scale: 1 }], nonlinear: { control: { type: "displacement", joint: "C", dof: "RZ", target: 0.02 }, save: { min_steps: 5, max_steps: 50 } } },
      ],
    };
    const m = normalizeModel(mm);
    const pts = (m.link_properties![0].nonlinear!.U1 as { points: [number, number][] }).points;
    expect(pts[0][0]).toBeCloseTo(-0.04, 12);
    expect(pts[0][1]).toBeCloseTo(-70, 9);
    expect(pts[2][0]).toBeCloseTo(0.01, 12);
    expect(m.load_cases[0].nonlinear!.control!.target).toBeCloseTo(0.03, 12);
    expect(m.load_cases[1].nonlinear!.control!.target).toBe(0.02);
    expect(m.load_cases[1].nonlinear!.save).toEqual({ min_steps: 5, max_steps: 50 });
  });
});

describe("the edits and their checks", () => {
  const m0 = normalizeModel(raw());

  it("a multilinear law through linkProperty.set, refused as the solver refuses it", () => {
    const prop = (points: unknown): LinkProperty => ({ id: "ML", stiffness: { U1: 4000 }, nonlinear: { U1: { law: "multilinear", points: points as [number, number][] } } });
    const m = applyCommand(m0, "linkProperty.set", { oldId: "ML", property: prop([[-0.01, -5], [0, 0], [0.02, 10]]) });
    expect(m.link_properties![0].nonlinear!.U1).toEqual({ law: "multilinear", points: [[-0.01, -5], [0, 0], [0.02, 10]] });
    refused(() => applyCommand(m0, "linkProperty.set", { oldId: "ML", property: prop([[0, 0]]) }), "err.lawPointsCount");
    refused(() => applyCommand(m0, "linkProperty.set", { oldId: "ML", property: prop([[0, 0], [1, NaN]]) }), "err.lawPointsNumbers");
    refused(() => applyCommand(m0, "linkProperty.set", { oldId: "ML", property: prop([[0, 0], [0, 5]]) }), "err.lawPointsOrder");
    refused(() => applyCommand(m0, "linkProperty.set", { oldId: "ML", property: prop([[-1, -1], [1, 1]]) }), "err.lawPointsOrigin");
  });

  it("displacement control and saving through loadCase.set: kept as the solver writes them", () => {
    const m = applyCommand(m0, "loadCase.set", { oldId: "UP", loadCase: caseSpec(m0, "UP", { control: { type: "displacement", monitor: "tip", target: 0.05 }, save: { min_steps: 20, max_steps: 40, positive_only: false } }) });
    expect(m.load_cases[0].nonlinear).toEqual({ control: { type: "displacement", monitor: "tip", target: 0.05 }, save: { min_steps: 20, max_steps: 40 } });
    // Back to load control, saving the end only: no field left.
    const plain = applyCommand(m, "loadCase.set", { oldId: "UP", loadCase: caseSpec(m, "UP", {}) });
    expect(plain.load_cases[0].nonlinear).toEqual({});
  });

  it("refuses a control or a saving the solver refuses", () => {
    const set = (nonlinear: LoadCaseSpec["nonlinear"]) => () => applyCommand(m0, "loadCase.set", { oldId: "UP", loadCase: caseSpec(m0, "UP", nonlinear) });
    refused(set({ control: { type: "displacement", joint: "Z", dof: "UX", target: 1 } }), "err.controlJoint");
    refused(set({ control: { type: "displacement", joint: "C", target: 1 } }), "err.controlWhat");
    refused(set({ control: { type: "displacement", monitor: "nope", target: 1 } }), "err.controlMonitor");
    refused(set({ control: { type: "displacement", monitor: "base", target: 1 } }), "err.controlMonitorKind");
    refused(set({ control: { type: "displacement", joint: "C", dof: "UX", target: NaN } }), "err.controlTarget");
    refused(set({ control: { type: "displacement", joint: "C", dof: "UX", target: 0 } }), "err.controlTargetZero");
    refused(set({ control: { type: "sideways" as never, joint: "C", dof: "UX", target: 1 } }), "err.controlType");
    refused(set({ save: { min_steps: 0 } }), "err.saveMin");
    refused(set({ save: { min_steps: 10, max_steps: 5 } }), "err.saveMax");
    refused(set({ save: { min_steps: 2.5 } }), "err.saveWhole");
  });

  it("a combination may take a case with steps, but not together with a response spectrum or history case (directly or through another combination)", () => {
    const withSpecAndHist: Model = {
      ...m0,
      spectrum_cases: [{ id: "SPEC", direction: "X", spectrum: "S1", modal: "M" } as unknown as NonNullable<Model["spectrum_cases"]>[number]],
      history_cases: [{ id: "TH", type: "direct", dt: 0.01, steps: 10, loads: [] } as unknown as NonNullable<Model["history_cases"]>[number]],
    };
    // Allowed: stepped case alone or with a static case, and adding steps to a case in a static-only combo.
    const cPush = applyCommand(withSpecAndHist, "combination.set", { oldId: null, combination: { id: "C1", type: "linear-add", items: [{ case: "PUSH", scale: 1 }] } });
    expect(cPush.load_combinations.map((k) => k.id)).toEqual(["C1"]);
    const plain = applyCommand(withSpecAndHist, "loadCase.set", { oldId: "UP", loadCase: caseSpec(withSpecAndHist, "UP", {}) });
    const staticCombo = applyCommand(plain, "combination.set", { oldId: null, combination: { id: "C1", type: "linear-add", items: [{ case: "UP", scale: 1 }] } });
    const upgradedStatic = applyCommand(staticCombo, "loadCase.set", { oldId: "UP", loadCase: caseSpec(staticCombo, "UP", { save: { min_steps: 10, max_steps: 100 } }) });
    expect(upgradedStatic.load_cases.find((c) => c.id === "UP")?.nonlinear?.save).toEqual({ min_steps: 10, max_steps: 100 });

    // Refused directly: stepped + spectrum or stepped + history.
    refused(() => applyCommand(withSpecAndHist, "combination.set", { oldId: null, combination: { id: "CS", type: "linear-add", items: [{ case: "PUSH", scale: 1 }, { case: "SPEC", scale: 1 }] } }), "err.comboWithSteps");
    refused(() => applyCommand(withSpecAndHist, "combination.set", { oldId: null, combination: { id: "CH", type: "linear-add", items: [{ case: "PUSH", scale: 1 }, { case: "TH", scale: 1 }] } }), "err.comboWithSteps");

    // Refused through another combination (both directions, and when editing a child combo).
    refused(() => applyCommand(cPush, "combination.set", { oldId: null, combination: { id: "C2", type: "linear-add", items: [{ combo: "C1", scale: 1 }, { case: "SPEC", scale: 1 }] } }), "err.comboWithSteps");
    const cHist = applyCommand(withSpecAndHist, "combination.set", { oldId: null, combination: { id: "CH1", type: "linear-add", items: [{ case: "TH", scale: 1 }] } });
    refused(() => applyCommand(cHist, "combination.set", { oldId: null, combination: { id: "CH2", type: "linear-add", items: [{ combo: "CH1", scale: 1 }, { case: "PUSH", scale: 1 }] } }), "err.comboWithSteps");
    const parentWithSpec = applyCommand(staticCombo, "combination.set", { oldId: null, combination: { id: "C2", type: "linear-add", items: [{ combo: "C1", scale: 1 }, { case: "SPEC", scale: 1 }] } });
    refused(() => applyCommand(parentWithSpec, "combination.set", { oldId: "C1", combination: { id: "C1", type: "linear-add", items: [{ case: "PUSH", scale: 1 }] } }), "err.comboWithSteps");

    // Refused when adding steps to a load case already combined (directly or transitively) with spectrum or history.
    const directSpecCombo = applyCommand(plain, "combination.set", { oldId: null, combination: { id: "CS1", type: "linear-add", items: [{ case: "UP", scale: 1 }, { case: "SPEC", scale: 1 }] } });
    refused(() => applyCommand(directSpecCombo, "loadCase.set", { oldId: "UP", loadCase: caseSpec(directSpecCombo, "UP", { save: { min_steps: 10, max_steps: 100 } }) }), "err.comboWithSteps");
    refused(() => applyCommand(parentWithSpec, "loadCase.set", { oldId: "UP", loadCase: caseSpec(parentWithSpec, "UP", { save: { min_steps: 10, max_steps: 100 } }) }), "err.comboWithSteps");
  });

  it("a renamed monitor follows into the control; one in use cannot be deleted", () => {
    const m = applyCommand(m0, "monitor.set", { oldId: "tip", monitor: { id: "roof", joint: "C", dof: "UX" } });
    expect(m.load_cases[2].nonlinear!.control!.monitor).toBe("roof");
    refused(() => applyCommand(m, "monitor.delete", { id: "roof" }), "err.monitorInUse");
  });

  it("the model check names a control whose joint is gone", () => {
    const control = (i: ReturnType<typeof checkModel>[number]) => JSON.stringify(i.message).includes("chk.control");
    expect(checkModel(m0).filter(control)).toEqual([]);
    const gone = { ...m0, load_cases: m0.load_cases.map((c) => (c.id === "PUSH" ? { ...c, nonlinear: { ...c.nonlinear, control: { ...c.nonlinear!.control!, joint: "Q" } } } : c)) };
    const issues = checkModel(gone).filter(control);
    expect(issues).toHaveLength(1);
    expect(JSON.stringify(issues[0].message)).toContain("PUSH");
  });
});
