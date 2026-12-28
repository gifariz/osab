import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import type { Model } from "../types";
import { applyTableChanges } from "./apply";
import "./registry";

function baseModel(): Model {
  return normalizeModel({
    format: 3,
    materials: [],
    sections: [],
    nodes: [{ id: "1", x: 0, y: 0, z: 0 }],
    frames: [],
    load_patterns: [
      { id: "DEAD", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] },
      { id: "LIVE", type: "live", self_weight: 0, node_loads: [], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "DEAD", type: "linear-static", loads: [{ pattern: "DEAD", scale: 1 }] },
      { id: "LIVE", type: "linear-static", loads: [{ pattern: "LIVE", scale: 1 }] },
    ],
    load_combinations: [
      { id: "ULS", type: "linear-add", items: [{ case: "DEAD", scale: 1.2 }, { case: "LIVE", scale: 1.6 }] },
      { id: "ENV", type: "envelope", items: [{ combo: "ULS", scale: 1 }] },
    ],
  });
}

describe("loadCombinations table def", () => {
  it("edits scale/type, adds a new combination, renames (updating references), and deletes", () => {
    const m = baseModel();
    const r1 = applyTableChanges(m, [
      {
        table: "loadCombinations",
        set: [
          { key: "ULS\x000", values: { scale: 1.4 } },
          { key: "ULS\x001", values: { scale: 1.7 } },
        ],
        add: [{ id: "SLS", type: "linear-add", part: "DEAD", scale: 1 }],
        remove: [],
      },
    ]);
    expect(r1.ok).toBe(true);
    if (!r1.ok) return;
    expect(r1.model.load_combinations.find((c) => c.id === "ULS")?.items).toEqual([
      { case: "DEAD", scale: 1.4 },
      { case: "LIVE", scale: 1.7 },
    ]);
    expect(r1.model.load_combinations.find((c) => c.id === "SLS")).toEqual({
      id: "SLS",
      type: "linear-add",
      items: [{ case: "DEAD", scale: 1 }],
    });

    // Rename ULS -> ULS1 and verify ENV updates its reference
    const r2 = applyTableChanges(r1.model, [
      {
        table: "loadCombinations",
        set: [
          { key: "ULS\x000", values: { id: "ULS1" } },
          { key: "ULS\x001", values: { id: "ULS1" } },
        ],
        add: [],
        remove: ["SLS\x000"],
      },
    ]);
    expect(r2.ok).toBe(true);
    if (!r2.ok) return;
    expect(r2.model.load_combinations.find((c) => c.id === "SLS")).toBeUndefined();
    expect(r2.model.load_combinations.find((c) => c.id === "ENV")?.items).toEqual([{ combo: "ULS1", scale: 1 }]);
  });

  it("rejects unknown part, self-loop, inconsistent type, and deleting a referenced combo", () => {
    const m = baseModel();
    const badPart = applyTableChanges(m, [
      { table: "loadCombinations", set: [], add: [{ id: "BAD", type: "linear-add", part: "NOPE", scale: 1 }], remove: [] },
    ]);
    expect(badPart.ok).toBe(false);

    const badLoop = applyTableChanges(m, [
      { table: "loadCombinations", set: [], add: [{ id: "LOOP", type: "linear-add", part: "LOOP", scale: 1 }], remove: [] },
    ]);
    expect(badLoop.ok).toBe(false);

    const badType = applyTableChanges(m, [
      { table: "loadCombinations", set: [{ key: "ULS\x001", values: { type: "srss" } }], add: [], remove: [] },
    ]);
    expect(badType.ok).toBe(false);

    const badDel = applyTableChanges(m, [
      { table: "loadCombinations", set: [], add: [], remove: ["ULS\x000", "ULS\x001"] },
    ]);
    expect(badDel.ok).toBe(false);
  });
});
