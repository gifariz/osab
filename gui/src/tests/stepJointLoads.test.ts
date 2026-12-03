// A joint load of one step of a multi-step pattern (`node_loads[].step`, docs/MODEL_FORMAT.md): a file opened and
// saved keeps it, in any units (a step has none), and Assign > Joint Loads adds to the joint's load of every step.

import { describe, expect, it } from "vitest";
import { savedFile } from "../model/test/savedFile";

import { loadsOn } from "../ui/ObjectProperties";
import { toKnM } from "../model/fileUnits";
import { normalizeModel, setNodeLoads } from "../model/ops";
import type { Model } from "../model/types";

/** A wind pattern of two user load sets (two steps) with a joint load in step 2 and one in every step. */
const file = (units: { force: string; length: string }, nodeLoads: unknown[]) => ({
  units,
  nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 0, y: 0, z: 10 }],
  stories: [{ id: "Base", z: 0 }, { id: "Story1", z: 10 }],
  diaphragms: [{ id: "D1" }],
  load_patterns: [
    {
      id: "W",
      type: "wind",
      auto: "user-wind",
      wind_loads: [
        { story: "Story1", diaphragm: "D1", fx: 1, x: 0, y: 0 },
        { story: "Story1", diaphragm: "D1", fy: 1, x: 0, y: 0, set: 2 },
      ],
      node_loads: nodeLoads,
    },
  ],
});

describe("joint loads by step", () => {
  it("a file opened and saved keeps each load's step, also from other units", () => {
    const loads = [{ node: "2", fx: 10, step: 2 }, { node: "2", fz: -5 }];
    const m = normalizeModel(file({ force: "kN", length: "m" }, loads));
    expect(m.load_patterns[0].node_loads).toEqual(loads);
    // Saved and opened again: the same model.
    expect(normalizeModel(savedFile(m))).toEqual(m);
    // In kip and ft: the forces converted, the step not (it has no unit).
    const kip = 4.4482216152605;
    const read = normalizeModel(toKnM(file({ force: "kip", length: "ft" }, loads)).model);
    const [one, all] = read.load_patterns[0].node_loads;
    expect(one.step).toBe(2);
    expect(one.fx).toBeCloseTo(10 * kip, 9);
    expect(all.step).toBeUndefined();
    expect(all.fz).toBeCloseTo(-5 * kip, 9);
  });

  it("a step that is not a whole number from 1 is not kept (the load acts in every step)", () => {
    const m = normalizeModel(file({ force: "kN", length: "m" }, [{ node: "2", fx: 1, step: 0 }, { node: "2", fx: 2, step: 1.5 }, { node: "2", fx: 3, step: "x" }]));
    expect(m.load_patterns[0].node_loads.map((l) => l.step)).toEqual([undefined, undefined, undefined]);
  });

  it("Assign > Joint Loads adds to the joint's load of every step and leaves a step's load as it is", () => {
    let m: Model = normalizeModel(file({ force: "kN", length: "m" }, [{ node: "2", fx: 10, step: 2 }]));
    m = setNodeLoads(m, "W", ["2"], { fx: 4 }, "add");
    expect(m.load_patterns[0].node_loads).toEqual([{ node: "2", fx: 10, step: 2 }, { node: "2", fx: 4 }]);
    m = setNodeLoads(m, "W", ["2"], { fx: 1 }, "add");
    expect(m.load_patterns[0].node_loads).toEqual([{ node: "2", fx: 10, step: 2 }, { node: "2", fx: 5 }]);
    // The joint's loads in the side panel say which step a load belongs to.
    expect(loadsOn(m, "W", "node", "2")).toEqual(["FX 10 (step 2)", "FX 5"]);
  });
});
