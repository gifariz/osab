import { readFileSync, readdirSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { beforeEach, describe, expect, it } from "vitest";

import { COMMANDS, gridArgs, runCommand, runCommandOut, type CommandName } from "../commands/registry";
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
  const displayCommands = new Set<CommandName>(["model.orient", "settings.notRun", "settings.units"]);
  const acceptanceCommands = new Set<CommandName>(["acceptance.set"]);
  const names = Object.keys(COMMANDS) as CommandName[];
  expect(names.length).toBeGreaterThan(0);
  for (const name of names) {
    expect(name).toMatch(/^[a-z][A-Za-z]*\.[a-z][A-Za-z]*$/);
    const expectedAffects = displayCommands.has(name) ? "display" : acceptanceCommands.has(name) ? "acceptance" : "analysis";
    expect(COMMANDS[name].affects, name).toBe(expectedAffects);
    // Display settings are not undo entries; analysis and acceptance edits are.
    expect(COMMANDS[name].options?.undo === false, name).toBe(displayCommands.has(name));
  }
  // The commands live in the registry only: no other module of commands/.
  const modules = import.meta.glob(["../commands/**/*.ts", "!../commands/registry.ts"]);
  expect(Object.keys(modules)).toEqual([]);
});

// Windows that still edit the model through the store's `edit` directly, with how many calls each makes. A model
// edit made from a window is a named command (`commands/registry.ts`): a file not listed here, or a count that
// grows, fails; a file moved onto named commands lowers or removes its row. Counted in files that use the store:
// calls of `.edit(`, the store's `edit` taken by a hook (`(s) => s.edit)`), and calls of an `edit(` so taken.
const DIRECT_EDITS: Record<string, number> = {
  "ui/Explorer.tsx": 2,
  "ui/ViewportPanel.tsx": 3,
  "ui/assignProperty.ts": 1,
  "ui/dialogs/AreaDialogs.tsx": 4,
  "ui/dialogs/AreaEditDialogs.tsx": 2,
  "ui/dialogs/AssignDialogs.tsx": 4,
  "ui/dialogs/CrackingDialogs.tsx": 3,
  "ui/dialogs/DefineDialogs.tsx": 7,
  "ui/dialogs/DiaphragmDialogs.tsx": 5,
  "ui/dialogs/EditDialogs.tsx": 2,
  "ui/dialogs/FrameEditDialogs.tsx": 1,
  "ui/dialogs/GroupsDialog.tsx": 3,
  "ui/dialogs/InsertionDialogs.tsx": 2,
  "ui/dialogs/LoadSetDialogs.tsx": 3,
  "ui/dialogs/MeshDialogs.tsx": 6,
  "ui/dialogs/ModalDialogs.tsx": 2,
  "ui/dialogs/ModelDialogs.tsx": 2,
  "ui/dialogs/ModifierDialogs.tsx": 2,
  "ui/dialogs/OffsetsDialog.tsx": 1,
  "ui/dialogs/OutputStationsDialog.tsx": 1,
  "ui/dialogs/ReleasesDialog.tsx": 1,
  "ui/dialogs/SpectrumDialogs.tsx": 4,
  "ui/dialogs/SpringDialogs.tsx": 1,
  "ui/dialogs/WallLabelsDialog.tsx": 3,
};

it("new model edits from windows are named commands, not direct store edits", () => {
  const src = fileURLToPath(new URL("..", import.meta.url));
  const call = /\.edit\(|=>\s*\w+\.edit\s*\)|(?<![.\w$])edit\(/g;
  const found: Record<string, number> = {};
  const walk = (dir: string) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, e.name);
      if (e.isDirectory()) walk(full);
      else if (/\.tsx?$/.test(e.name) && !e.name.includes(".test.")) {
        const path = relative(src, full).split(sep).join("/");
        if (path.startsWith("tests/") || path === "commands/registry.ts" || path === "state/slices/document.ts") continue;
        const code = readFileSync(full, "utf8");
        if (!/useStore|getState/.test(code)) continue;
        const n = code.match(call)?.length ?? 0;
        if (n) found[path] = n;
      }
    }
  };
  walk(src);
  for (const [path, n] of Object.entries(found)) expect(n, `${path}: a model edit from a window goes through runCommand`).toBeLessThanOrEqual(DIRECT_EDITS[path] ?? 0);
  for (const [path, n] of Object.entries(DIRECT_EDITS)) expect(found[path] ?? 0, `${path}: fewer direct edits now, lower its row`).toBe(n);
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
    runCommand("settings.units", { system: "MKS" });
    expect(get().model.gui?.units).toBe("MKS");
    expect(get()).toEqual({ ...before, model: get().model, dirty: true });
    expect(get().past).toBe(before.past);
    expect(get().future).toBe(before.future);
    expect(get().results).toBe(results);
    expect(get().meshView).toBe(mesh);
    get().markSaved("Untitled.osab", null);
    const saved = get();
    runCommand("settings.units", { system: "MKS" });
    expect(get()).toBe(saved);
    get().redo();
    expect(get().model.gui?.units).toBe("MKS");
    expect(get().model.nodes).toHaveLength(2);
  });

  it("updates run flags without changing history or results and reports invalid flags", () => {
    const before = get();
    expect(runCommand("settings.notRun", { cases: ["Live"] })).toBe(true);
    expect(get().model.not_run).toEqual(["Live"]);
    expect(get()).toEqual({ ...before, model: get().model, dirty: true });
    expect(get().past).toBe(before.past);
    expect(get().future).toBe(before.future);
    expect(get().results).toBe(results);
    expect(get().meshView).toBe(mesh);
    const changed = get();
    expect(runCommand("settings.notRun", { cases: ["Live", "Live"] })).toBe(true);
    expect(get()).toBe(changed);
    expect(runCommand("settings.notRun", { cases: ["missing"] })).toBe(false);
    expect(get().notice?.level).toBe("error");
    expect(get()).toEqual({ ...changed, notice: get().notice });
  });

  it("installs solver orientation with no history or dirty change", () => {
    const before = get();
    const oriented = structuredClone(before.model);
    expect(runCommand("model.orient", { model: oriented })).toBe(true);
    expect(get().model).toBe(oriented);
    expect(get()).toEqual({ ...before, model: oriented });
  });

  it("makes a joint move undoable and clears its results before orientation", () => {
    const before = get();
    expect(runCommand("joint.move", { id: "1", position: [0, 1, 4] })).toBe(true);
    expect(get().model.nodes[0].y).toBe(1);
    expect(get().past.at(-1)).toBe(before.model);
    expect(get().results).toBeNull();
    expect(get().meshView).toBeNull();
    const past = get().past;
    runCommand("model.orient", { model: structuredClone(get().model) });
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
    expect(runCommandOut("storyGrid.set", { stories: table, grid: gridArgs(invalid) })).toBeNull();
    expect(get().notice?.level).toBe("error");
    expect(get()).toEqual({ ...before, notice: get().notice });

    const valid = gridTableOf(grid, [moved, sub], DEFAULT_BUBBLE, [], true, origins);
    expect(runCommandOut("storyGrid.set", { stories: table, grid: gridArgs(valid) })?.out).toBeTruthy();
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
    expect(runCommandOut("storyGrid.set", { stories: table, grid: gridArgs(gridEdit) })?.out).toBeTruthy();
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
    expect(runCommandOut("storyGrid.set", { stories: table, grid: gridArgs(gridEdit) })?.out).toBeTruthy();
    expect(gridOf(get().model).systems).toStrictEqual([
      { name: "G2", x: [], y: [], bottom: "Base" },
      { name: "G3", x: [], y: [] },
    ]);
    if (editGrid) expect(gridOf(get().model).bubble).toBe(2);
  });
});
