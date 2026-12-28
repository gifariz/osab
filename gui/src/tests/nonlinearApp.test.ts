// The app's side of nonlinear step 2: the named commands, the Load Cases
// form's kinds with the format's checks, gap and hook laws, one-sided springs, the case status, the combination
// made a nonlinear case, and the soil side of one-sided area springs.

import { readFileSync } from "node:fs";

import { beforeEach, describe, expect, it } from "vitest";

import { COMMANDS, applyCommand, runCommand, type CommandName } from "../commands/registry";
import { headOf } from "../contract/resultCases";
import { editErrorText } from "../i18n/editError";
import { caseStatus } from "../model/caseStatus";
import { checkModel } from "../model/check";
import type { Message } from "../model/messages";
import { assignArea } from "../model/areaOps";
import { EditError, namableCases, nonlinearCaseFromCombination, nonlinearCaseName, normalizeModel, orderCases, patternSteps, setLoadCase, setSprings, upsertLinkProperty } from "../model/ops";
import { upsertSpringProp } from "../model/springs";
import type { CaseResult, LoadPattern, Model, Results } from "../model/types";
import { soilTicks } from "../scene/buildModelScene";
import { useStore } from "../state/store";
import { labelWithStatus, levelText, statusText } from "../ui/caseStatus";

const model = (): Model =>
  normalizeModel({
    materials: [{ id: "S", E: 200e6, nu: 0.3 }],
    sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
    area_sections: [{ id: "SLAB", type: "shell-thin", material: "S", thickness: 0.2 }],
    nodes: [{ id: "1" }, { id: "2", x: 3 }, { id: "3", x: 3, y: 3 }, { id: "4", y: 3 }, { id: "5", z: -1 }],
    frames: [{ id: "F", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
    areas: [{ id: "A", nodes: ["1", "2", "3", "4"], section: "SLAB" }],
    links: [{ id: "L", type: "linear", nodes: ["5", "1"], property: "LP" }],
    link_properties: [{ id: "LP", stiffness: { U1: 4000 } }],
    springs: [{ node: "2", uz: 900 }],
    line_spring_props: [{ id: "LS", u2: 1000 }],
    area_spring_props: [{ id: "AS", u3: 3000 }],
    load_patterns: [{ id: "DEAD", type: "dead" }, { id: "LIVE", type: "live" }, { id: "WIND", type: "wind" }],
    load_cases: [
      { id: "WIND", loads: [{ pattern: "WIND", scale: 1 }] },
      { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
      { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] },
    ],
  });

const refused = (f: () => unknown, key: string) => {
  try {
    f();
  } catch (e) {
    expect(e).toBeInstanceOf(EditError);
    expect((e as EditError).key).toBe(key);
    expect(editErrorText(e as EditError, "en")).not.toMatch(/^err\./);
    return;
  }
  throw new Error(`not refused: ${key}`);
};

const ids = (m: Model) => m.load_cases.map((c) => c.id);

describe("named commands", () => {
  const args: { [N in CommandName]?: unknown } = {
    "loadCase.set": { oldId: null, loadCase: { id: "NL", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {}, stiffness_from: null } },
    "loadCase.delete": { id: "WIND" },
    "loadCase.fromCombination": { combo: "ULS", id: "ULS-NL" },
    "linkProperty.set": { oldId: "LP", property: { id: "LP", stiffness: { U1: 4000 }, nonlinear: { U1: { law: "gap", stiffness: 9000, opening: 0.01 } } } },
    "linkProperty.delete": { id: "LP2" },
    "springProperty.set": { kind: "line", oldId: "LS", property: { id: "LS", u2: 1000, one_sided: { u2: "compression" } } },
    "springProperty.delete": { kind: "area", id: "AS" },
    "jointSprings.set": { nodes: ["2"], values: [0, 0, 900, 0, 0, 0], mode: "replace", sides: { uz: "compression" } },
  };
  const base = () => {
    const m = model();
    m.load_combinations = [{ id: "ULS", type: "linear-add", items: [{ case: "DEAD", scale: 1.2 }, { case: "LIVE", scale: 1.6 }] }];
    m.link_properties!.push({ id: "LP2" });
    return m;
  };

  it("each takes plain data that survives JSON, affects the analysis and edits the model", () => {
    for (const name of Object.keys(args) as CommandName[]) {
      expect(COMMANDS, name).toHaveProperty([name]);
      expect(COMMANDS[name].affects, name).toBe("analysis");
      const a = JSON.parse(JSON.stringify(args[name]));
      expect(a, name).toEqual(args[name]);
      const m = base();
      const next = applyCommand(m, name, a as never);
      expect(next, name).not.toEqual(m);
    }
  });

  it("refuses arguments that are not its plain data", () => {
    refused(() => applyCommand(base(), "loadCase.delete", { id: 3 } as never), "err.commandArgs");
    refused(() => applyCommand(base(), "jointSprings.set", { nodes: ["2"], values: [1, 2], mode: "replace" } as never), "err.commandArgs");
    refused(() => applyCommand(base(), "linkProperty.set", { oldId: null, property: new Date() } as never), "err.commandArgs");
    refused(() => applyCommand(base(), "springProperty.set", { kind: "point", oldId: null, property: {} } as never), "err.commandArgs");
  });

  describe("through the store", () => {
    const get = useStore.getState;
    beforeEach(() => {
      get().load(base(), "m.osab", null);
      get().markSaved("m.osab", null);
    });

    it("is one undo entry, and a refusal is the edit's message", () => {
      expect(runCommand("loadCase.fromCombination", { combo: "ULS", id: "ULS-NL" })).toBe(true);
      expect(get().model.load_cases.at(-1)).toEqual({ id: "ULS-NL", loads: [{ pattern: "DEAD", scale: 1.2 }, { pattern: "LIVE", scale: 1.6 }], nonlinear: {} });
      expect(get().past).toHaveLength(1);
      expect(get().dirty).toBe(true);
      get().undo();
      expect(ids(get().model)).toEqual(["WIND", "DEAD", "LIVE"]);
      const before = get().model;
      expect(runCommand("linkProperty.set", { oldId: "LP", property: { id: "LP", stiffness: { U1: 1 }, nonlinear: { U2: { law: "gap", stiffness: 1 } } } })).toBe(false);
      expect(get().model).toBe(before);
      expect(get().notice).toMatchObject({ level: "error", text: "U2 cannot have a gap or hook: this version takes them on U1 only." });
    });
  });

  it("is how the forms touched for nonlinear step 2 edit the model (no direct edit)", () => {
    const forms: [string, string][] = [
      ["../ui/dialogs/LoadPatternDialogs.tsx", "CaseForm"],
      ["../ui/dialogs/LinkDialogs.tsx", "LinkPropertiesDialog"],
      ["../ui/dialogs/SpringDialogs.tsx", "SpringPropsDialog"],
      ["../ui/dialogs/AssignDialogs.tsx", "SpringsDialog"],
    ];
    for (const [file, name] of forms) {
      const src = readFileSync(new URL(file, import.meta.url), "utf8");
      const start = src.search(new RegExp(`function ${name}\\(`));
      expect(start, name).toBeGreaterThan(0);
      const body = src.slice(start, src.indexOf("\n}\n", start));
      expect(body, name).toContain("runCommand(");
      expect(body, name).not.toMatch(/\bedit\(|\.edit\(|s\.edit\b/);
    }
  });
});

describe("the Load Cases form's kinds", () => {
  it("adds a nonlinear static case from zero and one continuing it, with its own P-Delta", () => {
    let m = setLoadCase(model(), null, { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {}, stiffness_from: null });
    m = setLoadCase(m, null, { id: "NL1", loads: [{ pattern: "LIVE", scale: 0.5 }], nonlinear: { continue_from: "NL0", geometry: "p-delta" }, stiffness_from: null });
    expect(m.load_cases.slice(3)).toEqual([
      { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
      { id: "NL1", loads: [{ pattern: "LIVE", scale: 0.5 }], nonlinear: { continue_from: "NL0", geometry: "p-delta" } },
    ]);
    // "none" is the default and left out; "large" is kept; a value the format does not know is refused.
    m = setLoadCase(m, "NL1", { id: "NL1", loads: [{ pattern: "LIVE", scale: 0.5 }], nonlinear: { continue_from: "NL0", geometry: "none" } });
    expect(m.load_cases[4].nonlinear).toEqual({ continue_from: "NL0" });
    m = setLoadCase(m, "NL1", { id: "NL1", loads: [{ pattern: "LIVE", scale: 0.5 }], nonlinear: { geometry: "large" } });
    expect(m.load_cases[4].nonlinear).toEqual({ geometry: "large" });
    refused(() => setLoadCase(m, "NL1", { id: "NL1", loads: [], nonlinear: { geometry: "corotational" as never } }), "err.nonlinearGeometry");
  });

  it("moves a case before the cases that name it, so a named case is listed earlier", () => {
    let m = setLoadCase(model(), null, { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} });
    // WIND (listed first) on NL0's end stiffness: WIND goes after NL0, the rest keep their order.
    m = setLoadCase(m, "WIND", { id: "WIND", loads: [{ pattern: "WIND", scale: 1 }], nonlinear: null, stiffness_from: "NL0" });
    expect(ids(m)).toEqual(["DEAD", "LIVE", "NL0", "WIND"]);
    expect(m.load_cases[3].stiffness_from).toBe("NL0");
    // Back to the model's stiffness: the field goes, the order stays.
    m = setLoadCase(m, "WIND", { id: "WIND", loads: [{ pattern: "WIND", scale: 1 }], nonlinear: null, stiffness_from: null });
    expect(m.load_cases[3]).toEqual({ id: "WIND", loads: [{ pattern: "WIND", scale: 1 }] });
    // A model without named cases keeps its order exactly.
    expect(orderCases(model().load_cases)).toEqual(model().load_cases);
  });

  it("refuses what the format refuses, with a message", () => {
    let m = model();
    m.cracking = {} as never;
    m = setLoadCase(m, null, { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} });
    m = setLoadCase(m, null, { id: "NL1", loads: [{ pattern: "LIVE", scale: 1 }], nonlinear: { continue_from: "NL0" } });
    refused(() => setLoadCase(m, "NL0", { id: "NL0", loads: [], nonlinear: { continue_from: "NL1" } }), "err.namedLoop");
    refused(() => setLoadCase(m, "NL0", { id: "NL0", loads: [], nonlinear: { continue_from: "NL0" } }), "err.namedSelf");
    refused(() => setLoadCase(m, "LIVE", { id: "LIVE", loads: [], stiffness_from: "DEAD" }), "err.namedNotStiffness");
    refused(() => setLoadCase(m, "LIVE", { id: "LIVE", loads: [], stiffness_from: "GONE" }), "err.namedUnknown");
    refused(() => setLoadCase(m, "NL0", { id: "NL0", loads: [], nonlinear: {}, stiffness_from: "NL1" }), "err.nonlinearStiffnessFrom");
    refused(() => setLoadCase(m, "NL0", { id: "NL0", loads: [], nonlinear: {}, cracked: {} }), "err.nonlinearCracked");
    // NL1 continues NL0: NL0 cannot become a linear case.
    refused(() => setLoadCase(m, "NL0", { id: "NL0", loads: [], nonlinear: null }), "err.caseNamedByOthers");
    // A multi-step pattern (two seismic directions) in a nonlinear case.
    m.load_patterns[2] = { ...m.load_patterns[2], type: "seismic", auto: "asce7-16", seismic: { directions: [{ dir: "X" }, { dir: "Y" }] } as never };
    refused(() => setLoadCase(m, null, { id: "NLW", loads: [{ pattern: "WIND", scale: 1 }], nonlinear: {} }), "err.nonlinearMultiStep");
    expect(editErrorText(new EditError("err.nonlinearMultiStep", { id: "NLW", pattern: "WIND", n: 2 }), "en")).toBe(
      "Load case NLW: a nonlinear static case cannot apply the multi-step load pattern WIND (2 steps).",
    );
  });

  it("offers the nonlinear cases a case may name, never one that depends on it", () => {
    let m = setLoadCase(model(), null, { id: "NL0", loads: [], nonlinear: {} });
    m = setLoadCase(m, null, { id: "NL1", loads: [], nonlinear: { continue_from: "NL0" } });
    m = setLoadCase(m, null, { id: "NL2", loads: [], nonlinear: {} });
    expect(namableCases(m, null)).toEqual(["NL0", "NL1", "NL2"]);
    expect(namableCases(m, "NL0")).toEqual(["NL2"]);
    expect(namableCases(m, "NL1")).toEqual(["NL0", "NL2"]);
    expect(namableCases(m, "LIVE")).toEqual(["NL0", "NL1", "NL2"]);
  });

  it("counts a pattern's steps as the solver does", () => {
    const p = (extra: Partial<LoadPattern>): LoadPattern => ({ id: "P", type: "wind", node_loads: [], frame_loads: [], area_loads: [], ...extra });
    expect(patternSteps(p({}))).toBe(1);
    expect(patternSteps(p({ node_loads: [{ node: "1", fx: 1, step: 3 }] }))).toBe(3);
    expect(patternSteps(p({ wind_loads: [{ story: "S", diaphragm: "D", x: 0, y: 0, set: 4 }] }))).toBe(4);
    expect(patternSteps(p({ type: "seismic", seismic: { directions: [{ dir: "X" }, { dir: "Y" }, { dir: "X" }] } as never }))).toBe(3);
    expect(patternSteps(p({ type: "seismic", seismic_spectrum: { directions: [{ dir: "X" }, { dir: "Y" }] } as never }))).toBe(2);
    expect(patternSteps(p({ auto: "asce7-16", wind: { all_cases: true } as never }))).toBe(12);
    expect(patternSteps(p({ auto: "kds41-12-00", wind: { all_cases: true } as never }))).toBe(1);
    expect(patternSteps(p({ auto: "kds41-12-00", wind: { across: true, torsion: true, high_rise: true } as never }))).toBe(4);
    expect(patternSteps(p({ auto: "kds41-12-00", wind: { across: true, torsion: true } as never }))).toBe(2);
  });
});

describe("a nonlinear case from a combination", () => {
  const withCombos = () => {
    const m = model();
    m.load_combinations = [
      { id: "GRAV", type: "linear-add", items: [{ case: "DEAD", scale: 1.2 }, { case: "LIVE", scale: 1.6 }] },
      { id: "ULS", type: "linear-add", items: [{ combo: "GRAV", scale: 0.5 }, { case: "DEAD", scale: 0.4 }, { case: "WIND", scale: -1 }] },
      { id: "ENV", type: "envelope", items: [{ case: "DEAD", scale: 1 }] },
      { id: "HAS_ENV", type: "linear-add", items: [{ combo: "ENV", scale: 1 }] },
    ];
    return m;
  };

  it("multiplies nested factors and adds a pattern's", () => {
    const m = nonlinearCaseFromCombination(withCombos(), "ULS");
    const c = m.load_cases.at(-1)!;
    expect(c.id).toBe("ULS-NL");
    expect(c.nonlinear).toEqual({});
    expect(c.loads.map((l) => l.pattern)).toEqual(["DEAD", "LIVE", "WIND"]);
    expect(c.loads.map((l) => l.scale)).toEqual([expect.closeTo(1.0, 12), expect.closeTo(0.8, 12), -1]);
    expect(nonlinearCaseName(m, "ULS")).toBe("ULS-NL2");
  });

  it("refuses what is not one sum of linear static loads", () => {
    const m = withCombos();
    refused(() => nonlinearCaseFromCombination(m, "ENV"), "err.comboToNlType");
    refused(() => nonlinearCaseFromCombination(m, "HAS_ENV"), "err.comboToNlType");
    const nl = setLoadCase(m, "DEAD", { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} });
    refused(() => nonlinearCaseFromCombination(nl, "GRAV"), "err.comboToNlNamed");
    const cracked = structuredClone(m);
    cracked.load_cases[1].cracked = {};
    refused(() => nonlinearCaseFromCombination(cracked, "GRAV"), "err.comboToNlCracked");
    const spec = structuredClone(m);
    spec.spectrum_cases = [{ id: "RS", function: "F", dir: "X" } as never];
    spec.load_combinations[0].items.push({ case: "RS", scale: 1 });
    refused(() => nonlinearCaseFromCombination(spec, "GRAV"), "err.comboToNlSpectrum");
    const zero = structuredClone(m);
    zero.load_combinations[0].items = [{ case: "DEAD", scale: 1 }, { case: "DEAD", scale: -1 }];
    refused(() => nonlinearCaseFromCombination(zero, "GRAV"), "err.comboToNlEmpty");
  });
});

describe("gap and hook laws", () => {
  const set = (m: Model, nonlinear: unknown, fixed: string[] = []) =>
    upsertLinkProperty(m, "LP", { id: "LP", fixed: fixed as never, stiffness: { U1: 4000 }, nonlinear: nonlinear as never });

  it("sets a gap or hook on U1, keeps it when not given, and {} removes it", () => {
    let m = set(model(), { U1: { law: "hook", stiffness: 9000, opening: 0 } });
    expect(m.link_properties![0]).toEqual({ id: "LP", stiffness: { U1: 4000 }, nonlinear: { U1: { law: "hook", stiffness: 9000 } } });
    m = upsertLinkProperty(m, "LP", { id: "LP", stiffness: { U1: 5000 } });
    expect(m.link_properties![0].nonlinear).toEqual({ U1: { law: "hook", stiffness: 9000 } });
    m = set(m, {});
    expect(m.link_properties![0]).toEqual({ id: "LP", stiffness: { U1: 4000 } });
  });

  it("refuses other directions, a fixed U1, and stiffness or opening out of range", () => {
    refused(() => set(model(), { U2: { law: "gap", stiffness: 1 } }), "err.linkLawDir");
    refused(() => upsertLinkProperty(model(), "LP", { id: "LP", fixed: ["U1"], nonlinear: { U1: { law: "gap", stiffness: 1 } } }), "err.linkLawFixed");
    refused(() => set(model(), { U1: { law: "gap", stiffness: 0 } }), "err.linkLawStiffness");
    refused(() => set(model(), { U1: { law: "gap", stiffness: 1, opening: -0.1 } }), "err.linkLawOpening");
    refused(() => set(model(), { U1: { law: "spring", stiffness: 1 } }), "err.linkLawKind");
  });
});

describe("one-sided springs", () => {
  it("line and area spring properties: the directions this version takes, each with a stiffness", () => {
    let m = upsertSpringProp(model(), "line", "LS", { id: "LS", u2: 1000, u3: 500, one_sided: { u2: "compression", u3: "tension" } });
    expect(m.line_spring_props![0]).toEqual({ id: "LS", u2: 1000, u3: 500, one_sided: { u2: "compression", u3: "tension" } });
    m = upsertSpringProp(m, "line", "LS", { id: "LS", u2: 1000, u3: 500 });
    expect(m.line_spring_props![0].one_sided).toEqual({ u2: "compression", u3: "tension" });
    m = upsertSpringProp(m, "line", "LS", { id: "LS", u2: 1000, u3: 500, one_sided: {} });
    expect(m.line_spring_props![0].one_sided).toBeUndefined();
    refused(() => upsertSpringProp(model(), "line", "LS", { id: "LS", u1: 5, u2: 1000, one_sided: { u1: "compression" } as never }), "spr.errSideDir");
    refused(() => upsertSpringProp(model(), "area", "AS", { id: "AS", u2: 5, u3: 3000, one_sided: { u2: "compression" } as never }), "spr.errSideDir");
    refused(() => upsertSpringProp(model(), "line", "LS", { id: "LS", u2: 1000, one_sided: { u3: "compression" } }), "spr.errSideStiffness");
    const area = upsertSpringProp(model(), "area", "AS", { id: "AS", u3: 3000, one_sided: { u3: "compression" } });
    expect(area.area_spring_props![0]).toEqual({ id: "AS", u3: 3000, one_sided: { u3: "compression" } });
  });

  it("joint springs: sides given are the joints' sides, in replace and add; delete and absent sides keep the rule", () => {
    let m = setSprings(model(), ["2"], [0, 0, 900, 0, 0, 0], "replace", { uz: "compression" });
    expect(m.springs[0]).toEqual({ node: "2", uz: 900, one_sided: { uz: "compression" } });
    // Add: stiffness sums, the given sides replace the joint's.
    m = setSprings(m, ["2"], [100, 0, 100, 0, 0, 0], "add", { ux: "tension" });
    expect(m.springs[0]).toEqual({ node: "2", ux: 100, uz: 1000, one_sided: { ux: "tension" } });
    // Absent sides: kept where the stiffness stays.
    m = setSprings(m, ["2"], [0, 0, 1000, 0, 0, 0], "replace");
    expect(m.springs[0]).toEqual({ node: "2", uz: 1000 });
    refused(() => setSprings(model(), ["2"], [0, 0, 900, 0, 0, 0], "replace", { ux: "compression" }), "err.springSideStiffness");
    refused(() => setSprings(model(), ["2"], [0, 0, 900, 0, 0, 900], "replace", { rz: "compression" } as never), "err.springSideDir");
    expect(setSprings(m, ["2"], [0, 0, 0, 0, 0, 0], "delete", { uz: "compression" }).springs).toEqual([]);
  });

  it("draws the soil on the area's -3 side and notes a floor whose local 3 points down", () => {
    let m = upsertSpringProp(model(), "area", "AS", { id: "AS", u3: 3000, one_sided: { u3: "compression" } });
    m.areas[0].area_spring = "AS";
    const corners = (mm: Model) => mm.areas[0].nodes.map((n) => {
      const j = mm.nodes.find((x) => x.id === n)!;
      return [j.x ?? 0, j.y ?? 0, j.z ?? 0] as [number, number, number];
    });
    const up = soilTicks(corners(m));
    expect(up).toHaveLength(5);
    for (const [a, b] of up) expect(b[2]).toBeLessThan(a[2]);
    expect(checkModel(m).some((i) => (i.message as Message).key === "chk.soilAbove")).toBe(false);
    const flipped = assignArea(m, ["A"], { reverse: true });
    for (const [a, b] of soilTicks(corners(flipped))) expect(b[2]).toBeGreaterThan(a[2]);
    const note = checkModel(flipped).find((i) => (i.message as Message).key === "chk.soilAbove");
    expect(note).toMatchObject({ level: "note", areas: ["A"] });
  });
});

describe("the case status", () => {
  const head = (id: string, extra: Partial<CaseResult> = {}): CaseResult => ({ id, displacements: [], reactions: [], frames: [], ...extra });
  const chain = () => {
    let m = model();
    m = setLoadCase(m, null, { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} });
    m = setLoadCase(m, null, { id: "NL1", loads: [{ pattern: "LIVE", scale: 1 }], nonlinear: { continue_from: "NL0" } });
    m = setLoadCase(m, null, { id: "ON1", loads: [{ pattern: "WIND", scale: 1 }], stiffness_from: "NL1" });
    m.load_combinations = [
      { id: "C1", type: "linear-add", items: [{ case: "NL0", scale: 1 }, { case: "DEAD", scale: 1 }] },
      { id: "C2", type: "linear-add", items: [{ combo: "C1", scale: 1 }] },
      { id: "C3", type: "linear-add", items: [{ case: "DEAD", scale: 1 }] },
      { id: "C4", type: "linear-add", items: [{ case: "LIVE", scale: 1 }] },
    ];
    return m;
  };
  const results = (level: number): Results => ({
    title: "",
    units: { force: "kN", length: "m" },
    notes: [],
    cases: [head("DEAD"), head("NL0", { level }), head("NL1", { level: 1 }), head("ON1"), head("C1", { combination: "linear-add", from_parts: true }), head("C2", { combination: "linear-add" }), head("C3", { combination: "linear-add" })],
    failed: [{ case: "LIVE", reason: "load case LIVE: something" }],
  });

  it("never shows a stopped case, or what rests on it, as finished", () => {
    const m = chain();
    const r = results(0.62);
    expect(caseStatus(m, r, "NL0")).toEqual({ kind: "stopped", level: 0.62 });
    expect(statusText(caseStatus(m, r, "NL0"))).toBe("Stopped at 0.62 of its load");
    expect(statusText(caseStatus(m, r, "NL1"))).toBe("Continues NL0, which stopped");
    expect(statusText(caseStatus(m, r, "ON1"))).toBe("On the stiffness of NL0, which stopped");
    expect(statusText(caseStatus(m, r, "C1"))).toBe("Adds NL0, which stopped");
    expect(statusText(caseStatus(m, r, "C2"))).toBe("Adds NL0, which stopped");
    expect(statusText(caseStatus(m, r, "C3"))).toBe("Finished");
    expect(statusText(caseStatus(m, r, "DEAD"))).toBe("Finished");
    expect(statusText(caseStatus(m, r, "LIVE"))).toBe("Not run: load case LIVE: something");
    expect(statusText(caseStatus(m, r, "C4"))).toBe("Left out: LIVE has no results");
    expect(statusText(caseStatus(m, r, "WIND"))).toBe("Not run");
    expect(statusText(caseStatus(m, null, "DEAD"))).toBe("Not run");
    expect(labelWithStatus(m, r, r.cases[1])).toBe("NL0 (Stopped at 0.62 of its load)");
    expect(labelWithStatus(m, r, r.cases[0])).toBe("DEAD");
    // The whole load reached: all finished.
    const whole = results(1);
    for (const id of ["NL0", "NL1", "ON1", "C1", "C2"]) expect(caseStatus(m, whole, id).kind, id).toBe("finished");
  });

  it("rounds a level down, so a stop never reads as the whole load", () => {
    expect(levelText(0.999)).toBe("0.99");
    expect(levelText(0.29)).toBe("0.29");
    expect(levelText(0)).toBe("0.00");
    expect(levelText(0.625)).toBe("0.62");
  });

  it("comes with the case's head from the run's summary", () => {
    expect(headOf(head("NL0", { level: 0.5, from_parts: true }))).toMatchObject({ level: 0.5, from_parts: true });
    expect(headOf(head("NL0", { level: 0 }))).toMatchObject({ level: 0 });
    expect(headOf(head("DEAD"))).not.toHaveProperty("level");
  });
});
