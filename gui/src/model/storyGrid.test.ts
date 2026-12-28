import { describe, expect, it } from "vitest";

import { DEFAULT_BUBBLE, mainSystem, mainUnused } from "./gridSystems";
import { newModel } from "./ops/new";
import { applyGridTable, glueJoints, gridTableOf } from "./ops/settings";
import { applyStoryTable, storyLevels, storyTableOf } from "./stories";
import type { Vec3 } from "./types";

describe("glue joints to moved grid lines", () => {
  it("returns the original model when no grid line moved", () => {
    const model = newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] });
    expect(glueJoints(model, new Map(), new Map())).toBe(model);
  });

  it("moves the matching joints, scales frame loads and clears affected stored meshes", () => {
    const model = newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] });
    const joints: Vec3[] = [[0, 0, 3], [4, 0, 3], [0, 4, 3], [0.0000005, 2, 0], [4, 4, 3], [6, 4, 3], [4, 6, 3]];
    model.nodes = joints.map(([x, y, z], i) => ({ id: String(i + 1), x, y, z }));
    model.frames = [{ id: "F", nodes: ["1", "2"], type: "frame", section: "FSEC1", material: "Steel" }];
    model.areas = [
      { id: "A", nodes: ["1", "2", "3"], section: "Slab1", user_mesh: { joints: joints.slice(0, 3), elements: [[0, 1, 2]] } },
      { id: "B", nodes: ["5", "6", "7"], section: "Slab1", user_mesh: { joints: joints.slice(4), elements: [[0, 1, 2]] } },
    ];
    model.load_patterns[0].frame_loads = [
      { frame: "F", type: "point", dir: "Z", at: 1, p: 10 },
      { frame: "F", type: "uniform", dir: "Z", from: 1, to: 3, w: 2 },
    ];

    const out = glueJoints(model, new Map([[0, -4]]), new Map([[0, 1]]));
    expect(out.nodes.map(({ x, y, z }) => [x, y, z])).toEqual([
      [-4, 1, 3], [4, 1, 3], [-4, 4, 3], [-4, 2, 0], ...joints.slice(4),
    ]);
    expect(out.load_patterns[0].frame_loads).toMatchObject([{ at: 2 }, { from: 2, to: 6 }]);
    expect(out.areas[0].user_mesh).toBeUndefined();
    expect(out.areas[1].user_mesh).toEqual(model.areas[1].user_mesh);
    expect(model.nodes[0]).toMatchObject({ x: 0, y: 0 });
    expect(model.areas[0].user_mesh).toBeDefined();
  });
});

describe("grid table", () => {
  it("ignores default settings and only glues lines with a previous ordinate", () => {
    const model = newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] });
    const grid = model.gui!.grid!;
    const main = mainSystem(grid);
    const origins = { xs: [{ orig: 0 }, { orig: 4 }], ys: [{ orig: 0 }, { orig: 4 }] };
    expect(gridTableOf(grid, [main], DEFAULT_BUBBLE, [], true, origins)).toBeNull();

    const next = { ...main, x: [{ label: "A", coord: 2 }, main.x[1], { label: "C", coord: 8 }] };
    const edited = gridTableOf(grid, [next], DEFAULT_BUBBLE, [], true, { ...origins, xs: [...origins.xs, {}] });
    expect(edited?.glueX).toEqual(new Map([[0, 2]]));
    expect(edited?.glueY.size).toBe(0);
    expect(edited?.next.x).toEqual(next.x);
  });
});

describe("main grid without a name or lines beside other systems (an import's)", () => {
  const g2 = { name: "G1", x0: 10, y0: 5, rotation: 30, x: [{ label: "A", coord: 0 }], y: [{ label: "1", coord: 0 }] };
  const grid = { x: [], y: [], stories: [{ label: "Base", z: 0 }], systems: [g2] };
  const origins = { xs: [], ys: [] };

  it("is not in use, and one with a name, a line or no other system is", () => {
    expect(mainUnused(grid)).toBe(true);
    expect(mainSystem(grid).name).toBe("");
    for (const used of [{ ...grid, name: "M" }, { ...grid, x: g2.x }, { ...grid, y: g2.y }, { ...grid, general: [{ label: "L", x1: 0, y1: 0, x2: 1, y2: 0 }] }, { ...grid, systems: [] }])
      expect(mainUnused(used)).toBe(false);
    expect(mainSystem({ ...grid, systems: [] }).name).toBe("G1");
  });

  it("lets the other system keep its name in the grid window, and stays without a name", () => {
    expect(gridTableOf(grid, [mainSystem(grid), g2], DEFAULT_BUBBLE, [], false, origins)).toBeNull();
    const edit = gridTableOf(grid, [mainSystem(grid), g2], 2, [], false, origins);
    const model = newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] });
    expect(applyGridTable(model, edit!).gui!.grid).toMatchObject({ x: [], y: [], systems: [g2], bubble: 2 });
    expect(applyGridTable(model, edit!).gui!.grid).not.toHaveProperty("name");
    // A main grid in use still needs its own name.
    expect(() => gridTableOf(grid, [{ ...mainSystem(grid), x: g2.x }, g2], 2, [], false, origins)).toThrow();
  });
});

describe("story table from edited heights", () => {
  const levels = [{ id: "Base", z: 0 }, { id: "Story1", z: 3 }, { id: "Story2", z: 6 }];
  const stories = levels.slice(1).map(({ id }) => ({ id, from: id }));

  it("skips unchanged levels, allowing for whitespace and rounding", () => {
    expect(storyTableOf(levels, " Base ", 5e-10, stories, [3, 3 + 5e-10])).toBeNull();
    expect(storyTableOf([], "Base", 0, [], [])).toBeNull();
  });

  it.each([true, false])("saves the first story table without moving existing joints (stored grid: %s)", (hasGrid) => {
    const model = newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [] });
    if (hasGrid) model.gui!.grid!.stories = [];
    else delete model.gui;
    delete model.stories;
    model.nodes = [{ id: "A", x: 1, y: 0, z: 5 }];
    const table = storyTableOf(storyLevels(model), "Ground", -1, [{ id: "Roof" }], [4]);
    expect(table).toEqual([{ id: "Ground", z: -1 }, { id: "Roof", z: 3 }]);
    const result = applyStoryTable(model, table!);
    expect(storyLevels(result.model)).toEqual(table);
    expect(result.model.nodes).toEqual(model.nodes);
    expect(storyLevels(model)).toEqual([]);
  });

  it("recognises a base-only edit and validates the first story names", () => {
    expect(storyTableOf([], "Base", 2, [], [])).toEqual([{ id: "Base", z: 2 }]);
    const model = newModel({ xSpacings: [], ySpacings: [], storyHeights: [] });
    delete model.gui;
    delete model.stories;
    expect(() => applyStoryTable(model, [{ id: "Roof", z: 0 }, { id: "Roof", z: 3 }]))
      .toThrow(expect.objectContaining({ key: "err.storyNameTwice" }));
  });

  it("keeps original story identities when a row is renamed and a new one is inserted", () => {
    const edited = [{ id: " Lower ", from: "Story1" }, { id: "Added" }, stories[1]];
    expect(storyTableOf(levels, " Ground ", -1, edited, [4, 1.23, 3])).toEqual([
      { id: "Ground", z: -1, from: "Base" },
      { id: "Lower", z: 3, from: "Story1" },
      { id: "Added", z: 4.23 },
      { id: "Story2", z: 7.23, from: "Story2" },
    ]);
  });

  it("rejects missing or nonpositive heights before building the table", () => {
    expect(() => storyTableOf(levels, "Base", 0, stories, [3, null])).toThrow(expect.objectContaining({ key: "sd.numbers" }));
    expect(() => storyTableOf(levels, "Base", 0, stories, [3, 0])).toThrow(expect.objectContaining({ key: "sd.numbers" }));
    expect(() => storyTableOf(levels, "Base", null, stories, [3, 3])).toThrow(expect.objectContaining({ key: "sd.numbers" }));
  });
});
