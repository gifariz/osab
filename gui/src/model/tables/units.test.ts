// Every number of the model that has a unit has it in its editable table: the same file read in kN and m and in N and
// cm. A number that changes with the file's units needs a quantity in its column, one that does not (a ratio) none.
// (N and mm would not do: a force per length is the same number there.)

import { expect, it } from "vitest";
import { toKnM } from "../fileUnits";
import { normalizeModel } from "../io/normalize";
import type { Model } from "../types";
import { allTableDefs } from "./registry";

const file = (force: string, length: string) =>
  normalizeModel(
    toKnM({
      units: { force, length },
      materials: [{ id: "C", type: "concrete", E: 30e6, nu: 0.2, G: 12e6, weight: 24, fc: 30e3 }, { id: "S", type: "steel", E: 200e6, nu: 0.3, weight: 77, fy: 355e3, fu: 490e3 }],
      sections: [{ id: "B", A: 0.2, I33: 4e-3, I22: 2e-3, I23: 1e-4, J: 3e-3, As2: 0.1, As3: 0.12, depth: 0.5, width: 0.4, modifiers: { A: 0.9 } }],
      area_sections: [{ id: "W", type: "shell-thin", material: "C", thickness: 0.25, modifiers: { f11: 0.7 } }],
      nodes: [{ id: "1", x: 1, y: 2, z: 3 }, { id: "2", x: 7, y: 2, z: 3 }, { id: "3", x: 7, y: 8, z: 3 }, { id: "4", x: 1, y: 8, z: 3 }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], section: "B", material: "C", angle: 30, modifiers: { I33: 0.5 } }],
      areas: [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "W", angle: 20 }],
      springs: [{ node: "2", ux: 1, uy: 2, uz: 3, rx: 4, ry: 5, rz: 6 }],
      load_patterns: [
        {
          id: "D",
          type: "dead",
          self_weight: 1,
          node_loads: [{ node: "2", fx: 1, fy: 2, fz: 3, mx: 4, my: 5, mz: 6 }],
          frame_loads: [{ type: "trapezoidal", frame: "F1", dir: "Z", w1: -2, w2: -4, from: 1, to: 3 }, { type: "point", frame: "F1", dir: "Z", p: -9, at: 4.5 }],
          area_loads: [{ area: "A1", dir: "Z", q: -3 }],
        },
      ],
      load_cases: [{ id: "D", type: "linear-static", loads: [{ pattern: "D", scale: 1.2 }] }],
      load_combinations: [{ id: "U", type: "linear-add", items: [{ case: "D", scale: 1.4 }] }],
    }).model as Model,
  );

it("a number with a unit in the file has it in its editable table, and a ratio has none", () => {
  const [m, cm] = [file("kN", "m"), file("N", "cm")];
  const wrong: string[] = [];
  const seen = new Set<string>();
  for (const def of allTableDefs()) {
    const other = def.rows(cm);
    def.rows(m).forEach((row, i) => {
      for (const c of def.columns.filter((x) => x.kind === "number")) {
        const [v, w] = [row.values[c.field], other[i].values[c.field]];
        if (typeof v !== "number" || typeof w !== "number" || v === 0) continue;
        seen.add(`${def.id}.${c.field}`);
        const hasUnit = Math.abs(w / v - 1) > 1e-9;
        if (hasUnit !== (c.quantity !== undefined && c.quantity !== "angle")) wrong.push(`${def.id}.${c.field}`);
      }
    });
  }
  expect([...new Set(wrong)]).toEqual([]);
  // Every number column of every editable table was compared.
  expect(allTableDefs().flatMap((d) => d.columns.filter((c) => c.kind === "number").map((c) => `${d.id}.${c.field}`)).filter((k) => !seen.has(k))).toEqual([]);
});
