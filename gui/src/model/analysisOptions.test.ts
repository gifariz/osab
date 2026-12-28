import { describe, expect, it } from "vitest";
import { savedFile } from "./test/savedFile";

import { newModel, normalizeModel, setDrillingStiffness, setEdgeTies, setInsertionOffsets, setWallPoisson } from "./ops";

const model = () => newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });

describe("Analysis Options: model-wide options", () => {
  it("insertion offsets moving the drawing only: written when on, left out when off, read back", () => {
    const m = setInsertionOffsets(model(), true);
    expect(m.insertion_offsets).toBe("drawing-only");
    expect(normalizeModel(savedFile(m)).insertion_offsets).toBe("drawing-only");
    const off = setInsertionOffsets(m, false);
    expect(off.insertion_offsets).toBeUndefined();
    expect("insertion_offsets" in savedFile(off)).toBe(false);
    expect(normalizeModel({ ...savedFile(off), insertion_offsets: "something" }).insertion_offsets).toBeUndefined();
  });

  it("drilling stiffness off: written when off, left out when on, read back", () => {
    const m = setDrillingStiffness(model(), false);
    expect(m.drilling_stiffness).toBe("off");
    expect(normalizeModel(savedFile(m)).drilling_stiffness).toBe("off");
    const on = setDrillingStiffness(m, true);
    expect(on.drilling_stiffness).toBeUndefined();
    expect("drilling_stiffness" in savedFile(on)).toBe(false);
  });

  it("edge constraints off: written when off, left out when on, read back", () => {
    const m = setEdgeTies(model(), false);
    expect(m.edge_ties).toBe("off");
    expect(normalizeModel(savedFile(m)).edge_ties).toBe("off");
    const on = setEdgeTies(m, true);
    expect(on.edge_ties).toBeUndefined();
    expect("edge_ties" in savedFile(on)).toBe(false);
  });

  it("walls without Poisson coupling: written when off, left out when on, read back", () => {
    const m = setWallPoisson(model(), false);
    expect(m.wall_poisson).toBe("off");
    expect(normalizeModel(savedFile(m)).wall_poisson).toBe("off");
    const on = setWallPoisson(m, true);
    expect(on.wall_poisson).toBeUndefined();
    expect("wall_poisson" in savedFile(on)).toBe(false);
  });
});
