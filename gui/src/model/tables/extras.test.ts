import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import type { Model } from "../types";
import { applyTableChanges } from "./apply";
import { setWallLabel } from "../wallLabels";
import "./registry";

function sampleModel(): Model {
  return normalizeModel({
    format: 3,
    materials: [{ id: "CONC", E: 30e9, nu: 0.2, rho: 2400 }],
    sections: [{ id: "B1", A: 0.1, I33: 1e-3, I22: 1e-3, J: 1e-4 }],
    area_sections: [{ id: "W1", type: "shell", thickness: 0.2, material: "CONC" }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 4, y: 0, z: 0 },
      { id: "3", x: 4, y: 0, z: 3 },
      { id: "4", x: 0, y: 0, z: 3 },
    ],
    frames: [{ id: "F1", nodes: ["1", "2"], section: "B1", material: "CONC", type: "frame", modifiers: { I33: 0.35 } }],
    areas: [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "W1", modifiers: { m11: 0.5 }, pier: "P1" }],
    pier_labels: [{ id: "P1" }],
    spandrel_labels: [{ id: "S1", multi_story: false }],
    groups: [{ id: "G1", frames: ["F1"] }],
    load_patterns: [],
    load_cases: [],
    load_combinations: [],
  });
}

describe("modifiers, labels, and groups table defs", () => {
  it("edits, adds, validates, and deletes frame and area modifiers", () => {
    const m = sampleModel();
    const r1 = applyTableChanges(m, [
      {
        table: "frameModifiers",
        set: [{ key: "frame\x00F1", values: { I33: 0.5, A: 0.8 } }],
        add: [{ kind: "section", object: "B1", I22: 0.7 }],
        remove: [],
      },
      {
        table: "areaModifiers",
        set: [{ key: "area\x00A1", values: { m11: 0.35, f11: 0.7 } }],
        add: [],
        remove: [],
      },
    ]);
    expect(r1.ok).toBe(true);
    if (!r1.ok) return;
    expect(r1.model.frames[0].modifiers).toEqual({ I33: 0.5, A: 0.8 });
    expect(r1.model.sections[0].modifiers).toEqual({ I22: 0.7 });
    expect(r1.model.areas[0].modifiers).toEqual({ m11: 0.35, f11: 0.7 });

    // Reject zero stiffness modifier
    const bad = applyTableChanges(r1.model, [
      { table: "frameModifiers", set: [{ key: "frame\x00F1", values: { I33: 0 } }], add: [], remove: [] },
    ]);
    expect(bad.ok).toBe(false);

    // Delete clears modifiers
    const del = applyTableChanges(r1.model, [
      { table: "areaModifiers", set: [], add: [], remove: ["area\x00A1"] },
    ]);
    expect(del.ok).toBe(true);
    if (del.ok) expect(del.model.areas[0].modifiers).toBeUndefined();
  });

  it("renamed pier and spandrel labels are followed by the objects and the acceptance checks' pier capacities", () => {
    const m = sampleModel();
    m.pier_labels = [{ id: "P1" }, { id: "P2" }];
    m.frames[0].pier = "P2";
    m.frames[0].spandrel = "S1";
    m.acceptance = {
      checks: [
        { id: "V", quantity: "force", force: "V2", at: "bottom", over: "R", statistic: "mean", piers: [{ pier: "P1", story: "L1", capacity: 100 }, { pier: "P2", story: "L1", capacity: 200 }] },
        { id: "D", quantity: "story_drift", limit: 0.02, over: "R", statistic: "mean" },
      ],
    };
    const piersOf = (x: Model) => x.acceptance!.checks![0].piers!.map((p) => [p.pier, p.capacity]);
    // In the table, two names swapped at once.
    const res = applyTableChanges(m, [
      { table: "pierLabels", set: [{ key: "P1", values: { id: "P2" } }, { key: "P2", values: { id: "P1" } }], add: [], remove: [] },
      { table: "spandrelLabels", set: [{ key: "S1", values: { id: "S9" } }], add: [], remove: [] },
    ]);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect([res.model.areas[0].pier, res.model.frames[0].pier, res.model.frames[0].spandrel]).toEqual(["P2", "P1", "S9"]);
    expect(piersOf(res.model)).toEqual([["P2", 100], ["P1", 200]]);
    // In the dialog.
    const one = setWallLabel(m, "pier", "P1", { id: "CORE" });
    expect(one.areas[0].pier).toBe("CORE");
    expect(piersOf(one)).toEqual([["CORE", 100], ["P2", 200]]);
    // A spandrel of the same name as a pier leaves the piers' rows alone.
    m.spandrel_labels = [{ id: "P1" }];
    expect(piersOf(setWallLabel(m, "spandrel", "P1", { id: "S2" }))).toEqual([["P1", 100], ["P2", 200]]);
  });

  it("edits, renames, and validates pier/spandrel labels and wall assignments", () => {
    const m = sampleModel();
    // Rename P1 -> P1A updates A1.pier
    const r1 = applyTableChanges(m, [
      { table: "pierLabels", set: [{ key: "P1", values: { id: "P1A", color: "#ff0000" } }], add: [{ id: "P2" }], remove: [] },
      { table: "spandrelLabels", set: [{ key: "S1", values: { multi_story: true } }], add: [], remove: [] },
    ]);
    expect(r1.ok).toBe(true);
    if (!r1.ok) return;
    expect(r1.model.areas[0].pier).toBe("P1A");
    expect(r1.model.spandrel_labels?.[0].multi_story).toBe(true);

    // Cannot delete assigned pier label
    const badDel = applyTableChanges(r1.model, [
      { table: "pierLabels", set: [], add: [], remove: ["P1A"] },
    ]);
    expect(badDel.ok).toBe(false);

    // Reassign A1 to P2 + S1, then delete P1A
    const r2 = applyTableChanges(r1.model, [
      { table: "wallLabelAssignments", set: [{ key: "area\x00A1", values: { pier: "P2", spandrel: "S1" } }], add: [], remove: [] },
    ]);
    expect(r2.ok).toBe(true);
    if (!r2.ok) return;
    expect(r2.model.areas[0].pier).toBe("P2");
    expect(r2.model.areas[0].spandrel).toBe("S1");
  });

  it("edits, adds, validates, and removes group members and groups", () => {
    const m = sampleModel();
    const r1 = applyTableChanges(m, [
      { table: "groups", set: [], add: [{ id: "G2", color: "#00ff00" }], remove: [] },
      {
        table: "groupAssignments",
        set: [],
        add: [
          { group: "G1", kind: "area", object: "A1" },
          { group: "G2", kind: "node", object: "1" },
        ],
        remove: ["G1\x00frame\x00F1"],
      },
    ]);
    expect(r1.ok).toBe(true);
    if (!r1.ok) return;
    const g1 = r1.model.groups?.find((g) => g.id === "G1");
    const g2 = r1.model.groups?.find((g) => g.id === "G2");
    expect(g1?.frames).toBeUndefined();
    expect(g1?.areas).toEqual(["A1"]);
    expect(g2?.nodes).toEqual(["1"]);

    // Unknown object rejected
    const bad = applyTableChanges(r1.model, [
      { table: "groupAssignments", set: [], add: [{ group: "G1", kind: "frame", object: "NOPE" }], remove: [] },
    ]);
    expect(bad.ok).toBe(false);
  });
});

describe("groups named by construction stages", () => {
  function staged(): Model {
    const m = sampleModel();
    m.groups = [{ id: "G1", frames: ["F1"] }, { id: "G2", areas: ["A1"] }, { id: "G3" }];
    m.load_cases = [
      { id: "CS", nonlinear: { stages: [{ add: [{ group: "G1" }], remove: [{ group: "G2" }], loads: [{ on: { group: "G1" } }] }] } },
    ] as unknown as Model["load_cases"];
    return m;
  }
  const stage = (m: Model) => m.load_cases[0].nonlinear!.stages![0];

  it("the stages follow new names, also when two groups swap theirs", () => {
    const r = applyTableChanges(staged(), [
      { table: "groups", set: [{ key: "G1", values: { id: "G2" } }, { key: "G2", values: { id: "G1" } }], add: [], remove: [] },
    ]);
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(stage(r.model).add![0].group).toBe("G2");
    expect(stage(r.model).remove![0].group).toBe("G1");
    expect(stage(r.model).loads![0].on).toEqual({ group: "G2" });
  });

  it("a group a stage uses is not deleted, one no stage uses is, and none is named All", () => {
    const del = (id: string) => applyTableChanges(staged(), [{ table: "groups", set: [], add: [], remove: [id] }]).ok;
    expect(del("G1")).toBe(false);
    expect(del("G3")).toBe(true);
    expect(applyTableChanges(staged(), [{ table: "groups", set: [], add: [{ id: "All" }], remove: [] }]).ok).toBe(false);
    expect(applyTableChanges(staged(), [{ table: "groups", set: [{ key: "G3", values: { id: "all" } }], add: [], remove: [] }]).ok).toBe(false);
  });
});
