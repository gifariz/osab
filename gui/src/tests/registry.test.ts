// The named-command registry: the commands the older command files held, each the same
// edit as the pure function it calls, with plain-data arguments, and run through the store with the old
// selection and undo rules.

import { beforeEach, describe, expect, it } from "vitest";

import { COMMANDS, applyCommand, applyCommandOut, runCommand, runCommandOut, type CommandName } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { assignArea } from "../model/areaOps";
import { mergeFrames } from "../model/frameMerge";
import { pos } from "../model/geometry";
import { assignLoadSet } from "../model/loadSets";
import {
  EditError, assignFrame, copyDefinition, deleteCombination, deleteLoadPattern, deleteObjects, setCodeLoads, setWindLoads,
  upsertCombination, upsertLoadPattern, moveNode, moveNodes, normalizeModel, setAreaCracking, setDiaphragm, setInMesh,
  setLinkProperty, setNotRun, setRestraints, setSpecial,
} from "../model/ops";
import { withUnits } from "../model/ops/settings";
import { removeStoredMeshes, storeMeshes } from "../model/storedMesh";
import { assignAreaSpring, assignLineSpring } from "../model/springs";
import type { Model, UserMesh } from "../model/types";
import { assignWallLabel } from "../model/wallLabels";
import { useStore } from "../state/store";

const mesh: UserMesh = { joints: [[0, 0, 0], [3, 0, 0], [3, 3, 0], [0, 3, 0]], elements: [[0, 1, 2, 3]] };

const model = (): Model =>
  normalizeModel({
    materials: [{ id: "S", E: 200e6, nu: 0.3 }, { id: "C", E: 30e6, nu: 0.2 }],
    sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }, { id: "Q", A: 0.02, I22: 2e-5, I33: 4e-5, J: 2e-5 }],
    area_sections: [{ id: "SLAB", type: "shell-thin", material: "S", thickness: 0.2 }, { id: "DECK", type: "shell-thin", material: "C", thickness: 0.15 }],
    nodes: [{ id: "1" }, { id: "2", x: 3 }, { id: "3", x: 3, y: 3 }, { id: "4", y: 3 }, { id: "5", z: -1 }, { id: "6", x: 6 }],
    frames: [
      { id: "F", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
      { id: "G", type: "frame", nodes: ["2", "6"], material: "S", section: "R" },
    ],
    areas: [{ id: "A", nodes: ["1", "2", "3", "4"], section: "SLAB", user_mesh: mesh }],
    links: [{ id: "L", type: "linear", nodes: ["5", "1"], property: "LP" }],
    link_properties: [{ id: "LP", stiffness: { U1: 4000 } }, { id: "LQ", stiffness: { U1: 8000 } }],
    line_spring_props: [{ id: "LS", u2: 1000 }],
    area_spring_props: [{ id: "AS", u3: 3000 }],
    load_patterns: [{ id: "DEAD", type: "dead" }, { id: "LIVE", type: "live" }, { id: "W", type: "wind" }],
    load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }, { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] }],
    pier_labels: [{ id: "P1" }],
    diaphragms: [{ id: "D1" }],
    shell_load_sets: [{ id: "OFFICE", loads: [{ pattern: "LIVE", q: 2.5 }] }],
    load_combinations: [{ id: "ULS", type: "linear-add", items: [{ case: "DEAD", scale: 1.2 }, { case: "LIVE", scale: 1.6 }] }],
  });

// Each moved command: its arguments (plain data) and the direct call of the pure function the old closure made.
const moved: { [N in CommandName]?: [unknown, (m: Model) => Model] } = {
  "objects.delete": [{ nodes: [], frames: ["G"], links: ["L"], areas: [] }, (m) => deleteObjects(m, [], ["G"], ["L"], [])],
  "frames.merge": [{ frames: ["F", "G"] }, (m) => mergeFrames(m, ["F", "G"]).model],
  "areas.removeStoredMeshes": [{ areas: ["A"] }, (m) => removeStoredMeshes(m, ["A"])],
  "areas.storeMeshes": [{ meshes: [{ area: "A", mesh: { ...mesh, joints: mesh.joints.map(([x, y, z]) => [x, y, z + 1]) } }] }, (m) => storeMeshes(m, new Map([["A", { ...mesh, joints: mesh.joints.map(([x, y, z]) => [x, y, z + 1] as [number, number, number]) }]]))],
  "joint.move": [{ id: "6", position: [6, 1, 0] }, (m) => moveNode(m, "6", [6, 1, 0])],
  // The solver's re-oriented model as read back (normalized), taken as it is.
  "model.orient": [{ model: moveNode(model(), "6", [6, 0, 1]) }, () => moveNode(model(), "6", [6, 0, 1])],
  "objects.wallLabel": [{ kind: "pier", label: "P1", frames: ["F"], areas: ["A"] }, (m) => assignWallLabel(m, "pier", "P1", { frames: ["F"], areas: ["A"] })],
  "objects.diaphragm": [{ nodes: ["3"], areas: ["A"], diaphragm: "D1" }, (m) => setDiaphragm(m, ["3"], ["A"], "D1")],
  "joints.coordinate": [{ joints: ["3", "4"], axis: 2, value: 0.5 }, (m) => moveNodes(m, ["3", "4"], (n) => [pos(n)[0], pos(n)[1], 0.5])],
  "joints.restraints": [{ joints: ["5"], flags: [true, true, true, false, false, false] }, (m) => setRestraints(m, ["5"], [true, true, true, false, false, false])],
  "objects.inMesh": [{ nodes: ["3"], frames: ["F"], value: true }, (m) => setInMesh(m, ["3"], ["F"], true)],
  "joints.special": [{ joints: ["4"], value: true }, (m) => setSpecial(m, ["4"], true)],
  "links.property": [{ links: ["L"], property: "LQ", angle: 30 }, (m) => setLinkProperty(m, ["L"], "LQ", 30)],
  "frames.section": [{ frames: ["F"], section: "Q", material: "" }, (m) => assignFrame(m, ["F"], { section: "Q", material: "S" })],
  "frames.assign": [{ frames: ["G"], patch: { angle: 90 } }, (m) => assignFrame(m, ["G"], { angle: 90 })],
  "frames.spring": [{ frames: ["F"], spring: "LS" }, (m) => assignLineSpring(m, ["F"], "LS")],
  "areas.assign": [{ areas: ["A"], patch: { section: "DECK" } }, (m) => assignArea(m, ["A"], { section: "DECK" })],
  "areas.spring": [{ areas: ["A"], spring: "AS" }, (m) => assignAreaSpring(m, ["A"], "AS")],
  "areas.cracking": [{ areas: ["A"], value: true }, (m) => setAreaCracking(m, ["A"], true)],
  "areas.loadSet": [{ areas: ["A"], loadSet: "OFFICE" }, (m) => assignLoadSet(m, ["A"], "OFFICE")],
  "loadPattern.set": [{ oldId: "LIVE", pattern: { id: "LIVE2", type: "live", self_weight: 0 } }, (m) => upsertLoadPattern(m, "LIVE", { id: "LIVE2", type: "live", self_weight: 0 })],
  "loadPattern.delete": [{ id: "W" }, (m) => deleteLoadPattern(m, "W")],
  "loadPattern.windLoads": [{ pattern: "W", rows: [], settings: { wind_point: "coordinates" } }, (m) => setWindLoads(m, "W", [], { wind_point: "coordinates" })],
  "loadPattern.codeLoads": [{ pattern: "W", kind: "asce7-16", spec: null }, (m) => setCodeLoads(m, "W", "asce7-16", null)],
  "combination.set": [{ oldId: null, combination: { id: "SLS", type: "envelope", items: [{ case: "DEAD", scale: 1 }, { combo: "ULS", scale: 1 }] } }, (m) => upsertCombination(m, null, { id: "SLS", type: "envelope", items: [{ case: "DEAD", scale: 1 }, { combo: "ULS", scale: 1 }] })],
  "combination.delete": [{ id: "ULS" }, (m) => deleteCombination(m, "ULS")],
  "definition.copy": [{ kind: "combo", id: "ULS" }, (m) => copyDefinition(m, "combo", "ULS").model],
  "settings.units": [{ system: "US" }, (m) => withUnits(m, "US")],
  "settings.notRun": [{ cases: ["DEAD"] }, (m) => setNotRun(m, ["DEAD"])],
};

describe("named commands of objects, properties and settings", () => {
  it("make the same model as the function they call, from arguments that survive JSON", () => {
    for (const [name, [args, direct]] of Object.entries(moved) as [CommandName, [unknown, (m: Model) => Model]][]) {
      expect(COMMANDS, name).toHaveProperty([name]);
      const a = JSON.parse(JSON.stringify(args));
      expect(a, name).toEqual(args);
      const m = model();
      const before = structuredClone(m);
      const next = applyCommand(m, name, a as never);
      expect(next, name).toEqual(direct(model()));
      // The pattern's user rows and code loads are cleared on a pattern without them: the same model, as directly.
      if (name !== "loadPattern.windLoads" && name !== "loadPattern.codeLoads") expect(next, `${name} changes the model`).not.toEqual(before);
      expect(m, `${name} leaves its model as it was`).toEqual(before);
    }
  });

  it("refuse arguments that are not their plain data", () => {
    const refused = (name: CommandName, args: unknown) => {
      let e: unknown;
      try {
        applyCommand(model(), name, args as never);
      } catch (x) {
        e = x;
      }
      expect(e, name).toBeInstanceOf(EditError);
      expect((e as EditError).key, name).toBe("err.commandArgs");
      expect(editErrorText(e as EditError, "en")).not.toMatch(/^err\./);
    };
    refused("objects.delete", { nodes: [], frames: ["F"], links: [] });
    refused("joint.move", { id: "1", position: [0, 0] });
    refused("joints.coordinate", { joints: ["1"], axis: 3, value: 1 });
    refused("joints.restraints", { joints: ["1"], flags: [1, 0, 0, 0, 0, 0] });
    refused("objects.wallLabel", { kind: "wall", label: null });
    refused("areas.storeMeshes", { meshes: new Map([["A", mesh]]) });
    refused("settings.units", { system: "CGS" });
    refused("storyGrid.set", { stories: null, grid: { next: {}, glueX: new Map(), glueY: [] } });
    refused("model.orient", { model: new Date() });
    refused("definition.copy", { kind: "group", id: "ULS" });
    refused("loadPattern.codeLoads", { pattern: "W", kind: "user-wind", spec: null });
    refused("loadPattern.windLoads", { pattern: "W", rows: [1], settings: {} });
  });

  it("give the window what the edit made", () => {
    const merged = applyCommandOut(model(), "frames.merge", { frames: ["F", "G"] });
    const direct = mergeFrames(model(), ["F", "G"]);
    expect(merged.out).toEqual({ ids: direct.ids, merged: direct.merged });
    expect(merged.out.merged).toBe(1);
    const copy = applyCommandOut(model(), "definition.copy", { kind: "pattern", id: "DEAD" });
    expect(copy.out).toBe(copyDefinition(model(), "pattern", "DEAD").id);
    expect(copy.model.load_patterns.map((p) => p.id)).toContain(copy.out);
  });
});

describe("named commands through the store", () => {
  const get = useStore.getState;
  beforeEach(() => {
    get().load(model(), "m.osab", null);
    get().markSaved("m.osab", null);
  });

  it("deleting objects clears the selection; other edits keep it; each is one undo entry", () => {
    get().select([{ kind: "frame", id: "F" }, { kind: "frame", id: "G" }], "replace");
    expect(runCommand("frames.spring", { frames: ["F"], spring: "LS" })).toBe(true);
    expect(get().selection.frames).toEqual(["F", "G"]);
    const before = get().model;
    expect(runCommand("objects.delete", { nodes: [], frames: ["G"], links: [], areas: [] })).toBe(true);
    expect(get().selection.frames).toEqual([]);
    expect(get().model.frames.map((f) => f.id)).toEqual(["F"]);
    get().undo();
    expect(get().model).toBe(before);
  });

  it("returns the output of an applied edit, and null with the refusal shown when refused", () => {
    const done = runCommandOut("frames.merge", { frames: ["F", "G"] });
    expect(done?.out.merged).toBe(1);
    expect(get().model.frames).toHaveLength(1);
    expect(runCommandOut("joint.move", { id: "missing", position: [0, 0, 0] })).toBeNull();
    expect(get().notice?.level).toBe("error");
  });
});
