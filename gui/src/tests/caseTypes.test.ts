// The table of case types behind Define > Load Cases: each case belongs to one type,
// a new case gets the chosen type's form, and every type has its text in both languages.

import { describe, expect, it } from "vitest";

import { en } from "../i18n/en";
import { id as idText } from "../i18n/id";
import { normalizeModel } from "../model/ops";
import type { Model } from "../model/types";
import { CASE_TYPES, caseTypeOf } from "../ui/dialogs/LoadPatternDialogs";

const model = (): Model =>
  normalizeModel({
    load_patterns: [{ id: "DEAD", type: "dead" }],
    load_cases: [
      { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
      { id: "NL", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
    ],
    modal_cases: [{ id: "Modal", modes: 12 }, { id: "Modal-NL", modes: 6, stiffness_from: "NL" }],
    spectrum_functions: [{ id: "F", points: [[0, 1], [1, 1]] }],
    spectrum_cases: [{ id: "RSX", loads: [{ direction: "U1", function: "F", scale: 1 }] }],
    time_functions: [{ id: "H1", dt: 0.01, values: [0, 1, 0] }],
    history_cases: [
      { id: "TH", type: "modal", loads: [{ dir: "X", function: "H1", scale: 1 }], steps: { count: 2, dt: 0.01 } },
      { id: "DH", type: "direct", loads: [{ dir: "X", function: "H1", scale: 1 }], steps: { count: 2, dt: 0.01 } },
    ],
  });

describe("case types", () => {
  it("each case of the model belongs to exactly one type", () => {
    const m = model();
    const ids = [...m.load_cases, ...(m.modal_cases ?? []), ...(m.spectrum_cases ?? []), ...(m.history_cases ?? [])].map((c) => c.id);
    expect(ids).toEqual(["DEAD", "NL", "Modal", "Modal-NL", "RSX", "TH", "DH"]);
    for (const id of ids) expect(CASE_TYPES.filter((k) => k.owns(m, id)), id).toHaveLength(1);
    expect(ids.map((id) => caseTypeOf(m, id, "spectrum").key)).toEqual(["static", "nonlinear", "modal", "modal", "spectrum", "history", "direct"]);
  });

  it("a new case takes the chosen type; a name not found shows a new static case", () => {
    const m = model();
    for (const k of CASE_TYPES) expect(caseTypeOf(m, null, k.key)).toBe(k);
    expect(caseTypeOf(m, "missing", "spectrum").key).toBe("static");
  });

  it("every type has its name in both languages, keys in a new case's order", () => {
    expect(CASE_TYPES.map((k) => k.key)).toEqual(["static", "nonlinear", "stages", "modal", "spectrum", "history", "direct", "buckling"]);
    for (const k of CASE_TYPES) {
      expect(en[k.label], k.label).toBeTruthy();
      expect(idText[k.label], k.label).toBeTruthy();
    }
  });
});
