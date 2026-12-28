import { describe, expect, it } from "vitest";

import { editErrorText } from "../i18n/editError";
import { replicateObjects } from "../model/edit";
import { EditError, copyDefinition, deleteLoadCase, deleteLoadPattern, normalizeModel, setLoadCase, setSprings, upsertLinkProperty, upsertLoadPattern } from "../model/ops";
import { upsertSpringProp } from "../model/springs";
import type { Model } from "../model/types";

const model = () => normalizeModel({
  version: 2,
  materials: [{ id: "S", E: 200e6, nu: 0.3 }],
  sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
  area_sections: [{ id: "SLAB", type: "shell-thin", material: "S", thickness: 0.2 }],
  nodes: [{ id: "1" }, { id: "2", x: 3 }, { id: "3", y: 3 }, { id: "4", z: -1 }],
  frames: [{ id: "F", type: "frame", nodes: ["1", "2"], material: "S", section: "R", line_spring: "LS" }],
  areas: [{ id: "A", nodes: ["1", "2", "3"], section: "SLAB", area_spring: "AS" }],
  links: [{ id: "L", type: "linear", nodes: ["4", "1"], property: "GAP" }],
  link_properties: [{ id: "GAP", stiffness: { U1: 4000 }, nonlinear: { U1: { law: "gap", stiffness: 6000, opening: 0.01 } } }],
  springs: [{ node: "2", ux: 500, uz: 900, one_sided: { ux: "tension", uz: "compression" } }],
  line_spring_props: [{ id: "LS", u2: 1000, u3: 2000, one_sided: { u2: "tension", u3: "compression" } }],
  area_spring_props: [{ id: "AS", u3: 3000, one_sided: { u3: "compression" } }],
  load_patterns: [{ id: "SEAT", type: "dead" }, { id: "LIVE", type: "live" }],
  load_cases: [
    { id: "SEAT", loads: [{ pattern: "SEAT", scale: 1 }], nonlinear: {} },
    { id: "NEXT", loads: [{ pattern: "LIVE", scale: 1 }], nonlinear: { continue_from: "SEAT", geometry: "p-delta" } },
    { id: "TANGENT", loads: [{ pattern: "LIVE", scale: 1 }], stiffness_from: "SEAT" },
  ],
});

describe("editing a model with nonlinear fields", () => {
  it("keeps a nonlinear static case's settings when its loads change", () => {
    const loads = [{ pattern: "LIVE", scale: 2 }];
    const m = setLoadCase(model(), "NEXT", { id: "NEXT", loads });
    expect(m.load_cases[1]).toEqual({ id: "NEXT", loads, nonlinear: { continue_from: "SEAT", geometry: "p-delta" } });
  });

  it("keeps the source of a linear case's stiffness when its loads change", () => {
    const loads = [{ pattern: "LIVE", scale: 2 }];
    const m = setLoadCase(model(), "TANGENT", { id: "TANGENT", loads });
    expect(m.load_cases[2]).toEqual({ id: "TANGENT", loads, stiffness_from: "SEAT" });
  });

  it.each<[string, (m: Model) => Model]>([
    ["directly", (m) => setLoadCase(m, "SEAT", { id: "BASE", loads: m.load_cases[0].loads })],
    ["through its load pattern", (m) => upsertLoadPattern(m, "SEAT", { id: "BASE", type: "dead" })],
  ])("carries references along when a case is renamed %s", (_path, rename) => {
    const m = model();
    m.not_run = ["SEAT"];
    m.load_combinations = [{ id: "COMBO", type: "linear-add", items: [{ case: "SEAT", scale: 1 }] }];
    const updated = rename(m);
    expect(updated.load_cases[0]).toMatchObject({ id: "BASE", nonlinear: {} });
    expect(updated.load_cases[1].nonlinear).toEqual({ continue_from: "BASE", geometry: "p-delta" });
    expect(updated.load_cases[2].stiffness_from).toBe("BASE");
    expect(updated.load_combinations[0].items[0].case).toBe("BASE");
    expect(updated.not_run).toEqual(["BASE"]);
    expect(m.load_cases[1].nonlinear?.continue_from).toBe("SEAT");
  });

  it.each([
    ["directly", deleteLoadCase],
    ["through its load pattern", deleteLoadPattern],
  ] as const)("names both dependent cases when deletion is attempted %s", (_path, remove) => {
    const error = new EditError("err.caseInCase", { id: "SEAT", list: "NEXT, TANGENT" });
    expect(() => remove(model(), "SEAT")).toThrow(expect.objectContaining({ key: error.key, params: error.params }));
    expect(editErrorText(error, "en")).toBe("Load case SEAT is used by load cases NEXT, TANGENT.");
    expect(editErrorText(error, "id")).toBe("Kasus beban SEAT dipakai oleh kasus beban NEXT, TANGENT.");
  });

  it.each(["NEXT", "TANGENT"])("keeps the settings when copying load case %s", (id) => {
    const m = model();
    const original = m.load_cases.find((c) => c.id === id);
    const copy = copyDefinition(m, "case", id);
    expect(copy.model.load_cases.find((c) => c.id === copy.id)).toEqual({ ...original, id: `${id}-copy` });
  });

  it("keeps the gap law when editing and renaming a link property", () => {
    const m = upsertLinkProperty(model(), "GAP", { id: "GAP2", stiffness: { U1: 4500 } });
    expect(m.link_properties).toEqual([{ id: "GAP2", stiffness: { U1: 4500 }, nonlinear: { U1: { law: "gap", stiffness: 6000, opening: 0.01 } } }]);
    expect(m.links[0].property).toBe("GAP2");
  });

  it("keeps a joint spring's sides when adding stiffness and drops the zeroed direction on replace", () => {
    const added = setSprings(model(), ["2"], [50, 0, 0, 0, 0, 0], "add");
    expect(added.springs).toEqual([{ node: "2", ux: 550, uz: 900, one_sided: { ux: "tension", uz: "compression" } }]);
    const replaced = setSprings(added, ["2"], [0, 0, 800, 0, 0, 0], "replace");
    expect(replaced.springs).toEqual([{ node: "2", uz: 800, one_sided: { uz: "compression" } }]);
    expect(setSprings(replaced, ["2"], [], "delete").springs).toEqual([]);
  });

  it("copies a selected joint's spring with its sides when replicating", () => {
    const m = model();
    const copy = replicateObjects(m, { nodes: ["2"], frames: [], links: [], areas: [] }, { kind: "linear", offset: [0, 6, 0], copies: 1 });
    expect(copy.model.springs).toEqual([m.springs[0], { ...m.springs[0], node: copy.created.nodes[0] }]);
  });

  it("keeps a line spring's positive direction one-sided when editing and renaming it", () => {
    const m = upsertSpringProp(model(), "line", "LS", { id: "LINE", u2: 0, u3: 2100 });
    expect(m.line_spring_props).toEqual([{ id: "LINE", u3: 2100, one_sided: { u3: "compression" } }]);
    expect(m.frames[0].line_spring).toBe("LINE");
  });

  it("keeps an area spring's side on rename and removes the field when its only side is zeroed", () => {
    const m = upsertSpringProp(model(), "area", "AS", { id: "SOIL", u3: 3100 });
    expect(m.area_spring_props).toEqual([{ id: "SOIL", u3: 3100, one_sided: { u3: "compression" } }]);
    expect(m.areas[0].area_spring).toBe("SOIL");
    const zeroed = upsertSpringProp(m, "area", "SOIL", { id: "SOIL", u3: 0 });
    expect(zeroed.area_spring_props).toEqual([{ id: "SOIL" }]);
  });
});
