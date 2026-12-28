import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { beforeAll, describe, expect, it } from "vitest";

import { WasmSolver } from "../ipc/wasm";
import { toKnM } from "../model/fileUnits";
import { normalizeModel, withFileFormat } from "../model/io/normalize";
import {
  applyMigratedWalls,
  generatedNameFromReply,
  hasLegacyWalls,
  objectsUsingHinge,
  refusalFromReply,
  viewModelWithLibrary,
  type AppliedFiberWall,
  type GeneratedHingesReply,
} from "../model/hingeLibrary";
import { runCommand } from "../commands/registry";
import { useStore } from "../state/store";
import {
  EditError,
  copyGeneratedHinge,
  deleteHingeProperty,
  deleteHingeRule,
  newModel,
  setAreaHinges,
  setFrameHinges,
  upsertHingeProperty,
  upsertHingeRule,
} from "../model/ops";
import type { Model } from "../model/types";

const wasmFile = fileURLToPath(new URL("../ipc/osab.wasm", import.meta.url));
let solver: WasmSolver;

beforeAll(async () => {
  if (!existsSync(wasmFile)) throw new Error("src/ipc/osab.wasm is missing. Build it first: npm run build:wasm");
  solver = await WasmSolver.load(readFileSync(wasmFile));
});

function wallModel(): Model {
  const m = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3] });
  m.materials = [
    {
      id: "C30",
      type: "concrete",
      E: 25e6,
      nu: 0.2,
      fc: 30_000,
      nonlinear: { hysteresis: "concrete", points: [[-0.003, -30_000], [-0.002, -30_000], [0, 0], [0.0001, 2000]] },
    },
    {
      id: "S500",
      type: "steel",
      E: 200e6,
      nu: 0.3,
      fy: 500_000,
      nonlinear: { hysteresis: "kinematic", points: [[-0.05, -550_000], [-0.0025, -500_000], [0, 0], [0.0025, 500_000], [0.05, 550_000]] },
    },
  ];
  m.area_sections = [
    { id: "W200", type: "shell-thin", material: "C30", thickness: 0.2, property_type: "wall" },
    { id: "W300", type: "shell-thin", material: "C30", thickness: 0.3, property_type: "wall" },
  ];
  m.nodes = [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 3, y: 0, z: 0 },
    { id: "3", x: 3, y: 0, z: 3 },
    { id: "4", x: 0, y: 0, z: 3 },
    { id: "5", x: 6, y: 0, z: 0 },
    { id: "6", x: 6, y: 0, z: 3 },
  ];
  m.areas = [
    { id: "A1", nodes: ["1", "2", "3", "4"], section: "W200" },
    { id: "A2", nodes: ["2", "5", "6", "3"], section: "W200" },
    { id: "A3", nodes: ["1", "2", "3", "4"], section: "W300" },
  ];
  m.sections = [{ id: "B1", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3 }];
  m.frames = [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "C30", section: "B1" }];
  return m;
}

describe("hinge library binding (model crate via WASM)", () => {
  it("matches model crate generated entries, applied fibers, and copy as editable", () => {
    let m = wallModel();
    m = upsertHingeRule(m, null, {
      id: "FW",
      type: "fiber-wall",
      layout: "even",
      thickness: { from: "section" },
      vertical: 0.005,
      strips: { concrete: 7, steel: 6 },
      concrete: { from: "section" },
      steel: "S500",
      bars_out_of_concrete: true,
    });
    m = setAreaHinges(m, ["A1", "A2", "A3"], [{ property: "FW" }]);

    const rep = solver.call<GeneratedHingesReply>("generated_hinges", m);
    expect(rep.error).toBeUndefined();
    const gens = rep.ok!.generated;
    expect(rep.ok!.errors).toEqual([]);
    expect(gens).toHaveLength(2);
    expect(gens[0].name).toBe("FW (t 0.2, c C30)");
    expect(gens[0].objects).toEqual(["A1", "A2"]);
    expect(gens[0].sources).toEqual([
      { field: "thickness", value: "0.2", from: "section W200" },
      { field: "concrete", value: "C30", from: "section W200" },
    ]);
    expect(gens[1].name).toBe("FW (t 0.3, c C30)");
    expect(gens[1].objects).toEqual(["A3"]);
    expect(generatedNameFromReply(rep.ok!, "A1", "FW")).toBe("FW (t 0.2, c C30)");

    // Applied wall fibers on A1: width = 3 m, thickness = 0.2 m, 7 concrete + 6 steel = 13 fibers.
    const appRep = solver.call<AppliedFiberWall>("applied_wall_hinge", { model: m, area: "A1", property: "FW" });
    expect(appRep.error).toBeUndefined();
    const app = appRep.ok!;
    expect(app.width).toBeCloseTo(3, 9);
    expect(app.thickness).toBeCloseTo(0.2, 9);
    expect(app.fibers).toHaveLength(13);
    expect(app.generated_name).toBe("FW (t 0.2, c C30)");
    const totalArea = app.fibers.reduce((s, f) => s + f.area, 0);
    expect(totalArea).toBeCloseTo(3 * 0.2, 9);

    // Copy as editable for A1 only: A1 switches to FW_A1, A2 stays on FW.
    m = copyGeneratedHinge(m, gens[0], "FW_A1", ["A1"]);
    expect(m.hinge_properties!.find((p) => p.id === "FW_A1")?.thickness).toBe(0.2);
    expect(m.areas.find((a) => a.id === "A1")?.hinges).toEqual([{ property: "FW_A1" }]);
    expect(m.areas.find((a) => a.id === "A2")?.hinges).toEqual([{ property: "FW" }]);
    expect(objectsUsingHinge(m, "FW_A1").areas).toEqual(["A1"]);

    // Delete guards work for both rules and definitions.
    expect(() => deleteHingeRule(m, "FW")).toThrow(EditError);
    expect(() => deleteHingeProperty(m, "FW_A1")).toThrow(EditError);
  });

  it("reports solver refusal when a rule omits concrete", () => {
    const m = wallModel();
    m.hinge_rules = [
      {
        id: "FW_NO_C",
        type: "fiber-wall",
        layout: "even",
        thickness: { from: "section" },
        vertical: 0.005,
        strips: { concrete: 7, steel: 6 },
        steel: "S500",
        bars_out_of_concrete: true,
      },
    ];
    m.areas[0].hinges = [{ property: "FW_NO_C" }];

    const rep = solver.call<GeneratedHingesReply>("generated_hinges", m);
    expect(rep.error).toBeUndefined();
    expect(rep.ok!.generated).toEqual([]);
    expect(refusalFromReply(rep.ok!, "FW_NO_C", "A1")).toContain("give the concrete material");
    expect(refusalFromReply(rep.ok!, "FW_NO_C")).toContain("give the concrete material");

    const app = solver.call<AppliedFiberWall>("applied_wall_hinge", { model: m, area: "A1", property: "FW_NO_C" });
    expect(app.error?.message).toContain("give the concrete material");
  });

  it("uses saved file units for generated names (FW (t 200) in mm vs FW (t 0.2) in m)", () => {
    const m = wallModel();
    m.units = { force: "N", length: "mm" };
    m.area_sections[0].thickness = 200;
    m.area_sections[1].thickness = 300;
    m.hinge_rules = [
      {
        id: "FW",
        type: "fiber-wall",
        layout: "even",
        thickness: { from: "section" },
        vertical: 0.005,
        strips: { concrete: 7, steel: 6 },
        concrete: "C30",
        steel: "S500",
        bars_out_of_concrete: true,
      },
    ];
    m.areas[0].hinges = [{ property: "FW" }];
    m.areas[2].hinges = [{ property: "FW" }];

    const rep = solver.call<GeneratedHingesReply>("generated_hinges", m);
    expect(rep.error).toBeUndefined();
    expect(rep.ok!.generated.map((g) => g.name)).toEqual(["FW (t 200)", "FW (t 300)"]);
  });

  it("stays fast on 920 walls in a single call", () => {
    const m = wallModel();
    m.hinge_rules = [
      {
        id: "FW",
        type: "fiber-wall",
        layout: "even",
        thickness: { from: "section" },
        vertical: 0.005,
        strips: { concrete: 7, steel: 6 },
        concrete: { from: "section" },
        steel: "S500",
        bars_out_of_concrete: true,
      },
    ];
    m.areas = Array.from({ length: 920 }, (_, i) => ({
      id: `W${i + 1}`,
      nodes: ["1", "2", "3", "4"],
      section: i % 2 === 0 ? "W200" : "W300",
      hinges: [{ property: "FW" }],
    }));

    const t0 = performance.now();
    const rep = solver.call<GeneratedHingesReply>("generated_hinges", m);
    const ms = performance.now() - t0;
    expect(rep.error).toBeUndefined();
    expect(rep.ok!.generated).toHaveLength(2);
    expect(rep.ok!.generated[0].objects).toHaveLength(460);
    expect(rep.ok!.generated[1].objects).toHaveLength(460);
    expect(ms).toBeLessThan(1000);
  });

  it("enforces solver-mirrored refusals on definitions, rules, and assignments", () => {
    let m = wallModel();
    const catchKey = (fn: () => void) => {
      try {
        fn();
        return null;
      } catch (e) {
        return e instanceof EditError ? e.key : null;
      }
    };

    expect(catchKey(() => upsertHingeProperty(m, null, { id: "X", type: "fiber-wall", behaviour: "capacity" }))).toBe("err.hingeNotBuilt");
    expect(catchKey(() => upsertHingeProperty(m, null, { id: "X", type: "p-m-m", behaviour: "capacity" }))).toBe("err.hingeNotBuilt");
    expect(catchKey(() => upsertHingeProperty(m, null, { id: "X", type: "single", behaviour: "capacity", direction: "V2", capacity: { from: "rebar" } }))).toBe("err.hingeSourceNotBuilt");
    expect(catchKey(() => upsertHingeRule(m, null, { id: "R", type: "fiber-wall", vertical: { from: "rebar" }, steel: "S500" }))).toBe("err.hingeSourceNotBuilt");

    m = upsertHingeProperty(m, null, { id: "SH1", type: "single", behaviour: "capacity", direction: "V2", capacity: 1500, over: "pier", horizontal: 0.0025 });
    expect(catchKey(() => upsertHingeRule(m, null, { id: "SH1", type: "fiber-wall", vertical: 0.005, steel: "S500" }))).toBe("err.nameExists");

    m = setFrameHinges(m, ["F1"], [{ property: "SH1" }]).model;
    expect(m.frames[0].hinges).toEqual([{ property: "SH1" }]);
    expect(catchKey(() => setFrameHinges(m, ["F1"], [{ property: "SH1" }, { property: "SH1", at: 0 }]))).toBe("err.hingeConflict");

    m = upsertHingeProperty(m, null, {
      id: "LW1",
      type: "fiber-wall",
      layout: "listed",
      width: 3,
      fibers: [{ x: -1, area: 0.1, material: "C30" }, { x: 1, area: 0.002, material: "S500" }],
    });
    m = setAreaHinges(m, ["A1"], [{ property: "LW1" }, { property: "SH1", at: "bottom" }]);
    expect(m.areas.find((a) => a.id === "A1")?.hinges).toEqual([{ property: "LW1" }, { property: "SH1", at: "bottom" }]);
    expect(catchKey(() => setAreaHinges(m, ["A1"], [{ property: "SH1" }, { property: "SH1" }]))).toBe("err.hingeConflict");

    const raw = { ...m, units: { force: "N", length: "mm" } };
    const conv = toKnM(raw).model as Model;
    expect(conv.hinge_properties!.find((p) => p.id === "SH1")!.capacity).toBeCloseTo(1.5, 9);
    expect(conv.hinge_properties!.find((p) => p.id === "LW1")!.width).toBeCloseTo(0.003, 9);
  });

  it("old wall_reinforcement model: byte-equal save unchanged, first edit converts in one undo step, solver fibers match", () => {
    // An a4-style model with wall_reinforcement on section W200 and an override on area A2.
    const rawA4 = {
      version: 4,
      units: { force: "kN", length: "m" },
      dimension: "3D",
      materials: [
        {
          id: "C30",
          type: "concrete",
          E: 25e6,
          nu: 0.2,
          fc: 30_000,
          nonlinear: { hysteresis: "concrete", points: [[-0.003, -30_000], [-0.002, -30_000], [0, 0], [0.0001, 2000]] },
        },
        {
          id: "S500",
          type: "steel",
          E: 200e6,
          nu: 0.3,
          fy: 500_000,
          nonlinear: { hysteresis: "kinematic", points: [[-0.05, -550_000], [-0.0025, -500_000], [0, 0], [0.0025, 500_000], [0.05, 550_000]] },
        },
      ],
      sections: [],
      area_sections: [
        {
          id: "W200",
          type: "shell-thin",
          material: "C30",
          thickness: 0.2,
          property_type: "wall",
          wall_reinforcement: { vertical: 0.005, concrete: "C30", steel: "S500" },
        },
      ],
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 3, y: 0, z: 0 },
        { id: "3", x: 3, y: 0, z: 3 },
        { id: "4", x: 0, y: 0, z: 3 },
        { id: "5", x: 6, y: 0, z: 0 },
        { id: "6", x: 6, y: 0, z: 3 },
      ],
      frames: [],
      areas: [
        { id: "A1", nodes: ["1", "2", "3", "4"], section: "W200" },
        { id: "A2", nodes: ["2", "5", "6", "3"], section: "W200", wall_reinforcement: { vertical: 0.008 } },
      ],
      supports: [],
      load_patterns: [],
      load_cases: [],
    };

    const opened = normalizeModel(rawA4);
    useStore.getState().load(opened, "a4-walls.osab.json", null);
    const loaded = useStore.getState().model;
    const savedBefore = JSON.stringify(withFileFormat(loaded), null, 2) + "\n";
    expect(hasLegacyWalls(loaded)).toBe(true);

    // Viewing the library through the binding returns migrated entries without mutating `loaded`.
    const rep = solver.call<GeneratedHingesReply>("generated_hinges", loaded);
    expect(rep.ok?.migrated?.hinge_rules.map((r) => r.id)).toEqual(["W200/fibers", "W200/fibers-2"]);
    expect(rep.ok?.generated.map((g) => g.rule)).toEqual(["W200/fibers", "W200/fibers-2"]);
    const view = viewModelWithLibrary(loaded, rep.ok);
    expect(view.hinge_rules?.map((r) => r.id)).toEqual(["W200/fibers", "W200/fibers-2"]);
    expect(view.area_sections[0].hinges).toEqual([{ property: "W200/fibers" }]);
    expect(view.areas.find((a) => a.id === "A2")?.hinges).toEqual([{ property: "W200/fibers-2" }]);

    // Saving without editing hinges keeps the file byte-for-byte equal.
    const savedUnchanged = JSON.stringify(withFileFormat(useStore.getState().model), null, 2) + "\n";
    expect(savedUnchanged).toBe(savedBefore);

    // Baseline fibers of unedited wall A1 before conversion.
    const fibersA1Before = solver.call<AppliedFiberWall>("applied_wall_hinge", { model: loaded, area: "A1", property: "W200/fibers" });
    expect(fibersA1Before.ok?.fibers.length).toBe(13);

    // First edit via Assign > Area Hinges on A2: converts whole model in ONE undo step.
    expect(runCommand("areaHinges.set", { areas: ["A2"], hinges: [{ property: "W200/fibers" }], migrated: rep.ok!.migrated })).toBe(true);
    const afterEdit = useStore.getState().model;
    expect(hasLegacyWalls(afterEdit)).toBe(false);
    expect(afterEdit.hinge_rules?.map((r) => r.id)).toEqual(["W200/fibers", "W200/fibers-2"]);
    expect(afterEdit.areas.find((a) => a.id === "A2")?.hinges).toEqual([{ property: "W200/fibers" }]);

    // Solver reads the exact same lowered fibers on unedited wall A1 after saving.
    const savedAfter = JSON.parse(JSON.stringify(withFileFormat(afterEdit))) as Model;
    const fibersA1After = solver.call<AppliedFiberWall>("applied_wall_hinge", { model: savedAfter, area: "A1", property: "W200/fibers" });
    expect(fibersA1After.ok?.fibers).toEqual(fibersA1Before.ok?.fibers);

    // One Undo goes straight back to the original wall_reinforcement form.
    useStore.getState().undo();
    const afterUndo = useStore.getState().model;
    expect(hasLegacyWalls(afterUndo)).toBe(true);
    expect(afterUndo.hinge_rules).toBeUndefined();
    expect(JSON.stringify(withFileFormat(afterUndo), null, 2) + "\n").toBe(savedBefore);

    // Direct applyMigratedWalls helper leaves non-wall fields untouched.
    const directMig = applyMigratedWalls(opened, rep.ok!.migrated!);
    expect(directMig.materials).toEqual(opened.materials);
    expect(directMig.nodes).toEqual(opened.nodes);
  });
});
