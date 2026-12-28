import { describe, expect, it } from "vitest";
import { normalizeModel } from "../io/normalize";
import { applyTableChange, applyTableChanges } from "./apply";
import type { Model } from "../types";

describe("multi-table apply order and large-model performance", () => {
  it("applies definitions before objects and deletions last across tables regardless of input order", () => {
    const m = normalizeModel({});
    m.materials = [{ id: "OLD_M", type: "steel", E: 200e6, nu: 0.3 }];
    m.sections = [{ id: "OLD_S", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6 }];
    m.nodes = [
      { id: "1", x: 0, y: 0, z: 0, special: true },
      { id: "2", x: 4, y: 0, z: 0, special: true },
    ];
    m.frames = [{ id: "M_OLD", type: "frame", nodes: ["1", "2"], section: "OLD_S", material: "OLD_M" }];

    // Pass changes in reverse dependency order: frames -> joints -> frameSections -> materials.
    // Also delete M_OLD + OLD_S + OLD_M together (must delete frame first, then section/material).
    const res = applyTableChanges(m, [
      {
        table: "frames",
        set: [],
        add: [{ name: "M_NEW", i: "10", j: "11", section: "NEW_S", material: "NEW_M" }],
        remove: ["M_OLD"],
      },
      {
        table: "joints",
        set: [],
        add: [
          { name: "10", x: 0, y: 5, z: 0 },
          { name: "11", x: 5, y: 5, z: 0 },
        ],
        remove: [],
      },
      {
        table: "frameSections",
        set: [],
        add: [{ name: "NEW_S", A: 0.02, I33: 2e-4, I22: 4e-5, J: 2e-6 }],
        remove: ["OLD_S"],
      },
      {
        table: "materials",
        set: [],
        add: [{ name: "NEW_M", type: "steel", E: 210e6, nu: 0.3 }],
        remove: ["OLD_M"],
      },
    ]);

    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.materials.map((x) => x.id)).toEqual(["NEW_M"]);
    expect(res.model.sections.map((x) => x.id)).toEqual(["NEW_S"]);
    expect(res.model.frames.map((x) => x.id)).toEqual(["M_NEW"]);
  });

  it("applies 5,000 changed rows in a 20,000-joint model in under 2 s", () => {
    const m: Model = normalizeModel({});
    m.diaphragms = [{ id: "D1" }];
    const nodes = [];
    for (let i = 0; i < 20000; i++) {
      const ix = i % 100;
      const iy = Math.floor(i / 100) % 20;
      const iz = Math.floor(i / 2000);
      nodes.push({ id: String(i + 1), x: ix * 2, y: iy * 2, z: iz * 3 });
    }
    m.nodes = nodes;

    const set = [];
    for (let i = 0; i < 5000; i++) {
      set.push({ key: String(i + 1), values: { x: (i % 100) * 2 + 0.1, diaphragm: "D1" } });
    }

    const t0 = performance.now();
    const res = applyTableChange(m, { table: "joints", set, add: [], remove: [] });
    const elapsedMs = performance.now() - t0;

    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.model.nodes[0].x).toBeCloseTo(0.1, 6);
    expect(res.model.nodes[4999].diaphragm).toBe("D1");
    console.log(`[perf] 20,000 joints, 5,000 changed: ${elapsedMs.toFixed(1)} ms`);
    expect(elapsedMs).toBeLessThan(2000);
  });
});
