import { describe, expect, it } from "vitest";

import { kindsOfCase } from "../contract/resultCases";
import { EditError, normalizeModel, setHistoryCase } from "../model/ops";
import type { CaseResult, HistoryCase, Model, Results } from "../model/types";
import { hasTable } from "../ui/tables/tableData";

function baseModel(): Model {
  return normalizeModel({
    stories: [{ name: "S1", elevation: 3 }],
    time_functions: [{ id: "F1", points: [[0, 0], [0.1, 1], [0.2, 0]] }],
    modal: { id: "Modal", modes: 3 },
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "M1", section: "S1" }],
    hinge_properties: [{ id: "H1", component: "M3", backbone: [[0, 0], [0.005, 100], [0.02, 110]], hysteresis: "kinematic" }],
    pier_labels: ["P1"],
  });
}

function refused(fn: () => unknown, key: string) {
  try {
    fn();
    expect.unreachable(`expected ${key}`);
  } catch (e) {
    expect(e).toBeInstanceOf(EditError);
    expect((e as EditError).key).toBe(key);
  }
}

describe("S5 envelope selection", () => {
  it("mirrors solver refusals for modal envelopes and unknown envelope kinds", () => {
    const m = baseModel();
    const modal: HistoryCase = {
      id: "MH1",
      type: "modal",
      loads: [{ dir: "X", function: "F1" }],
      steps: { count: 10, dt: 0.02 },
    };
    refused(() => setHistoryCase(m, null, { ...modal, output: { envelopes: ["primary"] } }), "err.hcOutputDirectOnly");

    const direct: HistoryCase = {
      id: "DH1",
      type: "direct",
      loads: [{ dir: "X", function: "F1" }],
      steps: { count: 10, dt: 0.02 },
    };
    refused(() => setHistoryCase(m, null, { ...direct, output: { envelopes: ["bogus" as never] } }), "err.hcEnvelope");
  });

  it("round-trips missing (all), subset, and empty (none) envelopes through saved JSON", () => {
    const m0 = baseModel();
    const allDefault = setHistoryCase(m0, null, {
      id: "DH_ALL",
      type: "direct",
      loads: [{ dir: "X", function: "F1" }],
      steps: { count: 10, dt: 0.02 },
    });
    const subset = setHistoryCase(allDefault, null, {
      id: "DH_TWO",
      type: "direct",
      loads: [{ dir: "X", function: "F1" }],
      steps: { count: 10, dt: 0.02 },
      output: { envelopes: ["primary", "stories"] },
    });
    const none = setHistoryCase(subset, null, {
      id: "DH_NONE",
      type: "direct",
      loads: [{ dir: "X", function: "F1" }],
      steps: { count: 10, dt: 0.02 },
      output: { envelopes: [] },
    });

    const reopened = normalizeModel(JSON.parse(JSON.stringify(none)));
    expect(reopened.history_cases?.map((h) => [h.id, h.output?.envelopes])).toEqual([
      ["DH_ALL", undefined],
      ["DH_TWO", ["primary", "stories"]],
      ["DH_NONE", []],
    ]);

    // No-change Apply is a no-op (exact model identity).
    expect(setHistoryCase(reopened, "DH_TWO", reopened.history_cases![1])).toBe(reopened);
    expect(setHistoryCase(reopened, "DH_NONE", reopened.history_cases![2])).toBe(reopened);
  });

  it("filters kindsOfCase and keeps omitted tables openable in Tables", () => {
    const m = baseModel();
    const cTwo: CaseResult = {
      id: "DH_TWO",
      step: "max",
      envelopes: ["primary", "stories"],
      has_frames: true,
      has_shells: true,
      displacements: [],
      reactions: [],
      frames: [],
    };
    const cCompOnly: CaseResult = {
      id: "DH_COMP",
      step: "max",
      envelopes: ["components"],
      has_frames: true,
      displacements: [],
      reactions: [],
      frames: [],
    };
    const r: Results = {
      title: "",
      units: m.units,
      notes: [],
      has_stories: true,
      has_piers: false,
      has_components: false,
      cases: [cTwo, cCompOnly],
    };

    expect(kindsOfCase(r, cTwo)).toEqual(["primary", "stories"]);
    expect(kindsOfCase(r, cCompOnly)).toEqual(["primary"]);
    expect(hasTable("forces", m, r)).toBe(true);
    expect(hasTable("componentStates", m, r)).toBe(true);
    expect(hasTable("pierForces", m, r)).toBe(true);
  });
});
