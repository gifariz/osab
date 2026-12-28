import { describe, expect, it } from "vitest";

import { addFrame, addNode, newModel, setRestraints } from "../model/ops";
import type { Model, Vec3 } from "../model/types";
import { DEFAULT_PREFS } from "../state/prefs";
import { isDeformedMode } from "../state/slices/display";
import { buildModelScene } from "./buildModelScene";
import { defaultViewOptions } from "./viewOptions";

function portal(): Model {
  let m = newModel({ xSpacings: [6], ySpacings: [], storyHeights: [4] });
  for (const p of [[0, 0, 0], [0, 0, 4], [6, 0, 4], [6, 0, 0]] as Vec3[]) m = addNode(m, p).model;
  const props = { type: "frame" as const, material: "Steel", section: "FSEC1" };
  m = addFrame(m, "1", "2", props).model;
  m = addFrame(m, "2", "3", props).model;
  m = addFrame(m, "4", "3", props).model;
  return setRestraints(m, ["1", "4"], [true, true, true, true, true, true]);
}

describe("the undeformed model under a deformed shape", () => {
  const scene = (dimmed: boolean, undeformed?: boolean) =>
    buildModelScene(portal(), { view: { kind: "3d", at: 0 }, selection: {}, highlight: {}, loadsPattern: null, dimmed, undeformed, options: { ...defaultViewOptions(), grid: true } }).scene;
  const objects = (s: ReturnType<typeof scene>) => s.lines.filter((l) => l.pick?.kind === "frame").length + s.points.filter((p) => p.pick?.kind === "node").length;

  it("is left out by default (a preference), drawn on request; the grid and the supports stay", () => {
    expect(DEFAULT_PREFS.showUndeformed).toBe(false);
    const shown = scene(true);
    const alone = scene(true, false);
    expect(objects(shown)).toBe(3 + 4);
    expect(objects(alone)).toBe(0);
    expect(alone.glyphs.filter((g) => g.kind === "fixed")).toHaveLength(2);
    expect(alone.lines.length).toBeGreaterThan(0); // the grid
    expect(scene(true, true)).toEqual(shown);
  });

  it("only matters under results: the model view always draws the model", () => {
    expect(objects(scene(false, false))).toBe(3 + 4);
  });

  it("applies to the deformed, mode and buckling shapes", () => {
    expect(["deformed", "modes", "buckling"].every((m) => isDeformedMode(m as never))).toBe(true);
    expect(["model", "forces", "shells", "cracked", "reactions", "lateral"].some((m) => isDeformedMode(m as never))).toBe(false);
  });
});
