import { describe, expect, it } from "vitest";

import { applyCommand, runCommand } from "../commands/registry";
import { EditError, limitStateUsers, normalizeModel, recordSetMeanCombos } from "../model/ops";
import { savedFile } from "../model/test/savedFile";
import type { AcceptanceCheck, Model } from "../model/types";
import { useStore } from "../state/store";
import { buildAcceptanceEdit, initAcceptanceDraft, renameDraftLimitState } from "../ui/dialogs/AcceptanceDialog";

function baseModel(): Model {
  return normalizeModel({
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [
      {
        id: "C30",
        E: 25e6,
        nu: 0.2,
        nonlinear: {
          hysteresis: "concrete",
          points: [
            [-0.003, -30_000],
            [-0.002, -30_000],
            [0, 0],
            [0.0001, 2000],
          ],
          limits: { IO: { compression: -0.002, tension: 0.0001 } },
        },
      },
    ],
    sections: [{ id: "R", A: 0.05, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    hinge_properties: [
      {
        id: "H1",
        type: "moment-rotation",
        direction: "M3",
        relative: { moment: false, rotation: false },
        points: [
          [0, 20],
          [0.02, 25],
        ],
        beyond_last: "extrapolate",
        hysteresis: "kinematic",
        limits: { IO: 0.002, LS: 0.01 },
      },
    ],
    link_properties: [
      {
        id: "LP1",
        nonlinear: {
          U1: {
            law: "plastic",
            points: [
              [0, 10],
              [0.01, 12],
            ],
            limits: { IO: 0.005 },
          },
        },
      },
    ],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "C30", section: "R" }],
    supports: [{ node: "1", fix: "fixed" }],
    spectrum_functions: [{ id: "SP", damping: 0.05, points: [[0, 1], [2, 1]] }],
    time_functions: [{ id: "TF", points: [[0, 0], [0.1, 1]] }],
    ground_motions: [{ id: "GM1", h1: "TF", unit: 1, scale: 1 }],
    history_cases: [{ id: "TH1", type: "direct", nonlinear: true, loads: [{ motion: "GM1" }], steps: { count: 10, dt: 0.01 } }],
    load_combinations: [
      { id: "MEAN_SET", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }] },
      { id: "OTHER_MEAN", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }] },
      { id: "LIN_COMBO", type: "linear-add", items: [{ case: "TH1", scale: 1 }] },
    ],
    record_sets: [
      {
        id: "RS1",
        motions: ["GM1"],
        target: { function: "SP", scale: 1 },
        periods: [0.2, 2.0],
        mean: "MEAN_SET",
      },
    ],
    limit_states: [{ id: "IO" }, { id: "LS" }, { id: "CP" }],
    acceptance: {
      checks: [
        { id: "DRIFT", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean" },
        { id: "COMP_IO", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "max" },
      ],
    },
  });
}

function editErr(fn: () => unknown): EditError {
  try {
    fn();
  } catch (e) {
    expect(e).toBeInstanceOf(EditError);
    return e as EditError;
  }
  throw new Error("expected EditError");
}

describe("acceptance model ops", () => {
  it("keeps a model without limit_states or acceptance byte-for-byte on empty apply", () => {
    const plain = normalizeModel({
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 3, y: 0, z: 0 }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
    });
    const before = JSON.stringify(plain);
    const after = applyCommand(plain, "acceptance.set", { limit_states: [], checks: [] });
    expect(after.limit_states).toBeUndefined();
    expect(after.acceptance).toBeUndefined();
    expect(JSON.stringify(after)).toBe(before);
  });

  it("preserves explicit empty limit_states and acceptance.checks written in a file, and omits newly emptied lists", () => {
    const withExplicitEmpty = normalizeModel({
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 3, y: 0, z: 0 }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      limit_states: [],
      acceptance: { checks: [] },
    });
    expect(withExplicitEmpty.limit_states).toEqual([]);
    expect(withExplicitEmpty.acceptance).toEqual({ checks: [] });
    const after = applyCommand(withExplicitEmpty, "acceptance.set", { limit_states: [], checks: [] });
    expect(after.limit_states).toEqual([]);
    expect(after.acceptance).toEqual({ checks: [] });

    // Non-empty lists cleared by the user are omitted when saved.
    const withOne = applyCommand(withExplicitEmpty, "acceptance.set", { limit_states: [{ id: "IO" }], checks: [] });
    expect(withOne.limit_states).toEqual([{ id: "IO" }]);
    const cleared = applyCommand(withOne, "acceptance.set", { limit_states: [], checks: [] });
    expect(cleared.limit_states).toBeUndefined();
  });

  it("preserves unknown fields on limit states, acceptance, and checks, and keeps limit state order", () => {
    const m = normalizeModel({
      ...baseModel(),
      limit_states: [
        { id: "IO", note: "immediate" },
        { id: "LS", note: "life-safety" },
      ],
      acceptance: {
        custom_top: 42,
        checks: [
          { id: "DRIFT", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean", extra_flag: true },
        ],
      },
    });
    const reordered = applyCommand(m, "acceptance.set", {
      limit_states: [m.limit_states![1], m.limit_states![0]],
      checks: m.acceptance!.checks!,
    });
    expect(reordered.limit_states).toEqual([
      { id: "LS", note: "life-safety" },
      { id: "IO", note: "immediate" },
    ]);
    expect((reordered.acceptance as Record<string, unknown>).custom_top).toBe(42);
    expect((reordered.acceptance!.checks![0] as unknown as Record<string, unknown>).extra_flag).toBe(true);
  });

  it("follows a limit state rename into materials, hinge properties, plastic link laws, and checks", () => {
    const m = baseModel();
    const renamed = applyCommand(m, "acceptance.set", {
      limit_states: [{ id: "IO_NEW" }, { id: "LS" }, { id: "CP" }],
      checks: m.acceptance!.checks!,
      renames: { IO: "IO_NEW" },
    });
    expect(renamed.materials[0].nonlinear?.limits).toEqual({
      IO_NEW: { compression: -0.002, tension: 0.0001 },
    });
    expect(renamed.hinge_properties?.[0].limits).toEqual({ IO_NEW: 0.002, LS: 0.01 });
    const u1Law = renamed.link_properties?.[0].nonlinear?.U1;
    expect(u1Law && "limits" in u1Law ? u1Law.limits : undefined).toEqual({ IO_NEW: 0.005 });
    expect(renamed.acceptance?.checks?.[1].limit_state).toBe("IO_NEW");
  });

  it("refuses deleting a limit state while in use and lists all four reference kinds", () => {
    const m = baseModel();
    expect(limitStateUsers(m, "IO")).toEqual(["C30", "H1", "LP1", "COMP_IO"]);
    const err = editErr(() =>
      applyCommand(m, "acceptance.set", {
        limit_states: [{ id: "LS" }, { id: "CP" }],
        checks: m.acceptance!.checks!,
      }),
    );
    expect(err.key).toBe("err.limitStateInUse");
    expect(err.params).toEqual({ id: "IO", list: "C30, H1, LP1, COMP_IO" });
    // Unused CP can be deleted freely.
    const withoutCp = applyCommand(m, "acceptance.set", {
      limit_states: [{ id: "IO" }, { id: "LS" }],
      checks: m.acceptance!.checks!,
    });
    expect(withoutCp.limit_states).toEqual([{ id: "IO" }, { id: "LS" }]);
  });

  it("refuses every invalid input matching solver/src/check/acceptance.rs", () => {
    const m = baseModel();
    expect(recordSetMeanCombos(m)).toEqual(["MEAN_SET"]);

    // Empty limit state id (not trimmed: whitespace-only is allowed by solver's is_empty()).
    expect(
      editErr(() => applyCommand(m, "acceptance.set", { limit_states: [{ id: "IO" }, { id: "LS" }, { id: "" }], checks: [] })).key,
    ).toBe("err.lsEmpty");
    const wsOk = applyCommand(m, "acceptance.set", { limit_states: [{ id: "IO" }, { id: "LS" }, { id: " " }], checks: [] });
    expect(wsOk.limit_states?.map((s) => s.id)).toEqual(["IO", "LS", " "]);

    // Duplicate limit state id.
    expect(
      editErr(() => applyCommand(m, "acceptance.set", { limit_states: [{ id: "IO" }, { id: "LS" }, { id: "IO" }], checks: [] })).key,
    ).toBe("err.lsDuplicate");

    // Empty and duplicate check ids.
    const drift: AcceptanceCheck = { id: "D1", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean" };
    expect(
      editErr(() => applyCommand(m, "acceptance.set", { limit_states: m.limit_states!, checks: [{ ...drift, id: "" }] })).key,
    ).toBe("err.accCheckEmpty");
    expect(
      editErr(() => applyCommand(m, "acceptance.set", { limit_states: m.limit_states!, checks: [drift, drift] })).key,
    ).toBe("err.accCheckDuplicate");

    // Non-positive / non-finite drift limits.
    for (const bad of [0, -0.01, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(
        editErr(() => applyCommand(m, "acceptance.set", { limit_states: m.limit_states!, checks: [{ ...drift, limit: bad }] })).key,
      ).toBe("err.accLimit");
    }

    // Unknown limit state on components check.
    expect(
      editErr(() =>
        applyCommand(m, "acceptance.set", {
          limit_states: m.limit_states!,
          checks: [{ id: "C1", quantity: "components", limit_state: "NOPE", over: "MEAN_SET", statistic: "mean" }],
        }),
      ).key,
    ).toBe("err.accUnknownLimitState");

    // `over` not naming a record set's mean combination.
    for (const badOver of ["", "MISSING", "LIN_COMBO", "OTHER_MEAN"]) {
      expect(
        editErr(() => applyCommand(m, "acceptance.set", { limit_states: m.limit_states!, checks: [{ ...drift, over: badOver }] })).key,
      ).toBe("err.accOver");
    }
  });

  it("omits fields that do not apply to a check's quantity", () => {
    const m = baseModel();
    const out = applyCommand(m, "acceptance.set", {
      limit_states: m.limit_states!,
      checks: [
        { id: "D1", quantity: "story_drift", limit: 0.02, limit_state: "IO", over: "MEAN_SET", statistic: "mean" },
        { id: "D2", quantity: "story_drift", at: "end", limit: 0.01, over: "MEAN_SET", statistic: "max" },
        { id: "C1", quantity: "components", limit: 0.02, at: "end", limit_state: "IO", over: "MEAN_SET", statistic: "mean" },
      ],
    });
    const checks = out.acceptance!.checks!;
    expect(checks[0]).toEqual({ id: "D1", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean" });
    expect("limit_state" in checks[0]).toBe(false);
    expect("at" in checks[0]).toBe(false);
    expect(checks[1]).toEqual({ id: "D2", quantity: "story_drift", at: "end", limit: 0.01, over: "MEAN_SET", statistic: "max" });
    expect(checks[2]).toEqual({ id: "C1", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "mean" });
    expect("limit" in checks[2]).toBe(false);
    expect("at" in checks[2]).toBe(false);
  });

  it("tracks check limit states by row key across clearing a field and typing through another id", () => {
    const m = normalizeModel({
      ...baseModel(),
      limit_states: [{ id: "IO" }, { id: "LS" }, { id: "LSX" }],
      acceptance: {
        checks: [
          { id: "COMP_IO", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "mean" },
          { id: "COMP_LS", quantity: "components", limit_state: "LS", over: "MEAN_SET", statistic: "mean" },
          { id: "COMP_LSX", quantity: "components", limit_state: "LSX", over: "MEAN_SET", statistic: "mean" },
        ],
      },
    });

    // Sequence 1: clear "IO" to "" then retype "IO2".
    let { draft } = initAcceptanceDraft(m);
    draft = renameDraftLimitState(draft, 0, "");
    draft = renameDraftLimitState(draft, 0, "I");
    draft = renameDraftLimitState(draft, 0, "IO2");
    const afterClear = applyCommand(m, "acceptance.set", buildAcceptanceEdit(draft));
    expect(afterClear.acceptance?.checks?.map((c) => [c.id, c.limit_state])).toEqual([
      ["COMP_IO", "IO2"],
      ["COMP_LS", "LS"],
      ["COMP_LSX", "LSX"],
    ]);
    expect(afterClear.hinge_properties?.[0].limits).toEqual({ IO2: 0.002, LS: 0.01 });

    // Sequence 2: rename "LSX" by way of "LS" to "LS2" — must not move COMP_LS.
    let { draft: d2 } = initAcceptanceDraft(m);
    d2 = renameDraftLimitState(d2, 2, "LS");
    d2 = renameDraftLimitState(d2, 2, "LS2");
    const afterThrough = applyCommand(m, "acceptance.set", buildAcceptanceEdit(d2));
    expect(afterThrough.acceptance?.checks?.map((c) => [c.id, c.limit_state])).toEqual([
      ["COMP_IO", "IO"],
      ["COMP_LS", "LS"],
      ["COMP_LSX", "LS2"],
    ]);
  });

  it("no-change Apply preserves key order, full limit precision, empty acceptance object, and makes no undo/dirty change", () => {
    const longLimit = 0.0123456789012345;
    const withLongAndOrder = normalizeModel({
      ...baseModel(),
      acceptance: {
        checks: [
          {
            id: "RESID",
            quantity: "story_drift",
            limit: longLimit,
            at: "end",
            over: "MEAN_SET",
            statistic: "mean",
            note: "tail-extra",
          },
          {
            id: "COMP_IO",
            quantity: "components",
            limit_state: "IO",
            over: "MEAN_SET",
            statistic: "max",
            extra_end: 7,
          },
        ],
      },
    });
    useStore.getState().load(withLongAndOrder, "acc-noop.osab", null);
    const loaded = useStore.getState().model;
    const beforeSaved = savedFile(loaded, "before no-change apply");
    const { draft } = initAcceptanceDraft(loaded);
    const edit = buildAcceptanceEdit(draft);

    expect(useStore.getState().dirty).toBe(false);
    expect(useStore.getState().past).toHaveLength(0);

    const ok = runCommand("acceptance.set", edit);
    expect(ok).toBe(true);
    expect(useStore.getState().dirty).toBe(false);
    expect(useStore.getState().past).toHaveLength(0);
    expect(useStore.getState().model).toBe(loaded);

    const afterSaved = savedFile(useStore.getState().model, "after no-change apply");
    expect(JSON.stringify(afterSaved)).toBe(JSON.stringify(beforeSaved));
    expect(Object.keys(afterSaved.acceptance!.checks![0])).toEqual([
      "id",
      "quantity",
      "limit",
      "at",
      "over",
      "statistic",
      "note",
    ]);
    expect(afterSaved.acceptance!.checks![0].limit).toBe(longLimit);

    // Empty `"acceptance": {}` is also kept verbatim and is a no-op on Apply.
    const withEmptyAcc = normalizeModel({
      ...baseModel(),
      acceptance: {},
    });
    useStore.getState().load(withEmptyAcc, "acc-empty.osab", null);
    const loadedEmpty = useStore.getState().model;
    const emptyBefore = savedFile(loadedEmpty, "before empty acceptance apply");
    expect(emptyBefore.acceptance).toEqual({});
    const { draft: emptyDraft } = initAcceptanceDraft(loadedEmpty);
    expect(runCommand("acceptance.set", buildAcceptanceEdit(emptyDraft))).toBe(true);
    expect(useStore.getState().dirty).toBe(false);
    expect(useStore.getState().past).toHaveLength(0);
    expect(useStore.getState().model).toBe(loadedEmpty);
    const emptyAfter = savedFile(useStore.getState().model, "after empty acceptance apply");
    expect(JSON.stringify(emptyAfter)).toBe(JSON.stringify(emptyBefore));
    expect(emptyAfter.acceptance).toEqual({});
  });
});
