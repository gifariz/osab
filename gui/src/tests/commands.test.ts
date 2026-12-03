import { beforeEach, describe, expect, it } from "vitest";

import { applyJointOrientation, moveJointPosition } from "../commands/objects";
import { setRunFlags, setUnitSystem } from "../commands/settings";
import { editStoryGrid } from "../commands/storyGrid";
import { DEFAULT_BUBBLE, mainSystem } from "../model/gridSystems";
import { addNode, gridOf } from "../model/ops";
import { gridTableOf } from "../model/ops/settings";
import { storyLevels, storyTableOf } from "../model/stories";
import type { MeshInfo, Results } from "../model/types";
import { startModel, useStore } from "../state/store";

const get = useStore.getState;
const results: Results = { title: "", units: { force: "kN", length: "m" }, notes: [], cases: [] };
const mesh: MeshInfo = { joints: [], shells: [], frames: [], edge_constraints: [] };

it("every model command declares its effect on results", () => {
  const modules = import.meta.glob<Record<string, unknown>>(
    ["../commands/**/*.ts", "!../commands/command.ts"], { eager: true },
  );
  const displayCommands = new Set(["applyJointOrientation", "setRunFlags", "setUnitSystem"]);
  expect(Object.keys(modules).length).toBeGreaterThan(0);
  for (const [path, commands] of Object.entries(modules)) {
    for (const [name, command] of Object.entries(commands)) {
      expect(typeof command, `${path}: ${name}`).toBe("function");
      expect(command, `${path}: ${name}`).toHaveProperty("affects", displayCommands.has(name) ? "display" : "analysis");
    }
  }
});

describe("model commands", () => {
  beforeEach(() => {
    get().load(startModel(), "Untitled.osab", null);
    get().edit((m) => addNode(m, [0, 0, 4]).model);
    get().edit((m) => addNode(m, [2, 0, 4]).model);
    get().undo();
    get().markSaved("Untitled.osab", null);
    get().setResults(results);
    get().setMeshView(mesh);
    get().setDisplay({ mode: "forces" });
  });

  it("updates display units without changing history or results and carries them through redo", () => {
    const before = get();
    setUnitSystem("MKS");
    expect(get().model.gui?.units).toBe("MKS");
    expect(get()).toEqual({ ...before, model: get().model, dirty: true });
    expect(get().past).toBe(before.past);
    expect(get().future).toBe(before.future);
    expect(get().results).toBe(results);
    expect(get().meshView).toBe(mesh);
    get().markSaved("Untitled.osab", null);
    const saved = get();
    setUnitSystem("MKS");
    expect(get()).toBe(saved);
    get().redo();
    expect(get().model.gui?.units).toBe("MKS");
    expect(get().model.nodes).toHaveLength(2);
  });

  it("updates run flags without changing history or results and reports invalid flags", () => {
    const before = get();
    expect(setRunFlags(["Live"])).toBe(true);
    expect(get().model.not_run).toEqual(["Live"]);
    expect(get()).toEqual({ ...before, model: get().model, dirty: true });
    expect(get().past).toBe(before.past);
    expect(get().future).toBe(before.future);
    expect(get().results).toBe(results);
    expect(get().meshView).toBe(mesh);
    const changed = get();
    expect(setRunFlags(["Live", "Live"])).toBe(true);
    expect(get()).toBe(changed);
    expect(setRunFlags(["missing"])).toBe(false);
    expect(get().notice?.level).toBe("error");
    expect(get()).toEqual({ ...changed, notice: get().notice });
  });

  it("installs solver orientation with no history or dirty change", () => {
    const before = get();
    const oriented = structuredClone(before.model);
    expect(applyJointOrientation(oriented)).toBe(true);
    expect(get().model).toBe(oriented);
    expect(get()).toEqual({ ...before, model: oriented });
  });

  it("makes a joint move undoable and clears its results before orientation", () => {
    const before = get();
    const moved = moveJointPosition("1", [0, 1, 4]);
    expect(moved?.nodes[0].y).toBe(1);
    expect(get().past.at(-1)).toBe(before.model);
    expect(get().results).toBeNull();
    expect(get().meshView).toBeNull();
    const past = get().past;
    applyJointOrientation(structuredClone(get().model));
    expect(get().past).toBe(past);
    get().undo();
    expect(get().model).toBe(before.model);
  });

  it("applies the story and grid tables together in one edit or rejects both", () => {
    const before = get();
    const grid = gridOf(before.model);
    const main = mainSystem(grid);
    const moved = { ...main, x: [{ ...main.x[0], coord: 1 }, main.x[1]] };
    const origins = { xs: [{ orig: 0 }, { orig: 6 }], ys: [{ orig: 0 }, { orig: 6 }] };
    const table = storyTableOf(storyLevels(before.model), "Base", 0, [{ id: "Roof", from: "Story1" }], [5]);
    const sub = { name: "Upper grid", x: [], y: [], top: "Roof" };
    const invalid = gridTableOf(grid, [moved, sub], DEFAULT_BUBBLE, [{ label: "Roof", z: 12 }], true, origins);
    expect(editStoryGrid(table, invalid)).toBe(false);
    expect(get().notice?.level).toBe("error");
    expect(get()).toEqual({ ...before, notice: get().notice });

    const valid = gridTableOf(grid, [moved, sub], DEFAULT_BUBBLE, [], true, origins);
    expect(editStoryGrid(table, valid)).toBeTruthy();
    expect(get().model.nodes[0]).toMatchObject({ x: 1, z: 5 });
    expect(gridOf(get().model).systems).toEqual([sub]);
    expect(get().past).toEqual([...before.past, before.model]);
    expect(get().results).toBeNull();
    expect(get().meshView).toBeNull();
    get().undo();
    expect(get().model).toBe(before.model);
  });

  it.each([false, true])("carries renamed stories into every grid range (grid edited: %s)", (editGrid) => {
    const model = startModel();
    const grid = gridOf(model);
    const systems = [
      { name: "G2", x: [], y: [], bottom: "Base", top: "Story1" },
      { name: "G3", x: [], y: [], top: "Base" },
    ];
    grid.systems = systems;
    get().load(model, "grids.osab", null);
    // Reuse the previous base name for the upper story to distinguish identity from name.
    const table = storyTableOf(storyLevels(model), "Ground", 0, [{ id: "Base", from: "Story1" }], [4]);
    const gridEdit = gridTableOf(grid, [mainSystem(grid), ...systems], editGrid ? 2 : DEFAULT_BUBBLE, [], false, { xs: [], ys: [] });
    expect(Boolean(gridEdit)).toBe(editGrid);
    expect(editStoryGrid(table, gridEdit)).toBeTruthy();
    expect(gridOf(get().model).systems).toEqual([
      { ...systems[0], bottom: "Ground", top: "Base" }, { ...systems[1], top: "Ground" },
    ]);
    if (editGrid) expect(gridOf(get().model).bubble).toBe(2);
    get().undo();
    expect(gridOf(get().model).systems).toEqual(systems);
  });

  it.each([
    [false, false], [false, true], [true, false], [true, true],
  ])("clears deleted story limits (grid edited: %s, name reused: %s)", (editGrid, reuseName) => {
    const model = startModel();
    const grid = gridOf(model);
    grid.systems = [
      { name: "G2", x: [], y: [], bottom: "Base", top: "Story1" },
      { name: "G3", x: [], y: [], bottom: "Story1" },
    ];
    get().load(model, "grids.osab", null);
    const table = storyTableOf(storyLevels(model), "Base", 0, reuseName ? [{ id: "Story1" }] : [], reuseName ? [6] : []);
    const gridEdit = gridTableOf(grid, [mainSystem(grid), ...grid.systems], editGrid ? 2 : DEFAULT_BUBBLE, [], false, { xs: [], ys: [] });
    expect(Boolean(gridEdit)).toBe(editGrid);
    expect(editStoryGrid(table, gridEdit)).toBeTruthy();
    expect(gridOf(get().model).systems).toStrictEqual([
      { name: "G2", x: [], y: [], bottom: "Base" },
      { name: "G3", x: [], y: [] },
    ]);
    if (editGrid) expect(gridOf(get().model).bubble).toBe(2);
  });
});
