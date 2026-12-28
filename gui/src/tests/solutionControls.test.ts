// Solution controls: direct history (`factor`, `tolerance`, `iterations`,
// `line_search`, `substeps.min`, `on_no_balance`) and nonlinear static (`tolerance`, `iterations`, `events`).
// Verifies mirrored solver refusals in en and id, lossless round-trip through saved files, and no-op Apply.

import { afterEach, describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { setLang, t } from "../i18n";
import { editErrorText } from "../i18n/editError";
import { fileFormat, normalizeModel } from "../model/io/normalize";
import { EditError } from "../model/ops";
import { savedFile } from "../model/test/savedFile";
import type { HistoryCase, LoadCase, Model } from "../model/types";
import { useStore } from "../state/store";

const base = (): Model =>
  normalizeModel({
    materials: [{ id: "S", E: 200e6, nu: 0.3 }],
    sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 }],
    nodes: [{ id: "1" }, { id: "2", z: 3 }],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
    supports: [{ node: "1", fix: "fixed" }],
    load_patterns: [{ id: "DEAD", type: "dead" }],
    load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }],
    modal: { id: "Modal", modes: 1 },
    time_functions: [{ id: "TF", dt: 0.01, values: [0, 1, 0] }],
    history_cases: [
      { id: "MH", type: "modal", loads: [{ dir: "X", function: "TF" }], steps: { count: 10, dt: 0.01 } },
      { id: "LIN", type: "direct", loads: [{ dir: "X", function: "TF" }], steps: { count: 10, dt: 0.01 } },
      { id: "NL", type: "direct", nonlinear: true, loads: [{ dir: "X", function: "TF" }], steps: { count: 10, dt: 0.01 } },
    ],
  });

const refused = (f: () => unknown, key: string) => {
  let err: unknown;
  try {
    f();
  } catch (e) {
    err = e;
  }
  expect(err, key).toBeInstanceOf(EditError);
  expect((err as EditError).key).toBe(key);
  expect(editErrorText(err as EditError, "en")).not.toMatch(/err\./);
  expect(editErrorText(err as EditError, "id")).not.toMatch(/err\./);
};

describe("direct history solution controls", () => {
  const editNl = (patch: Partial<HistoryCase>) => {
    const m = base();
    const nl = m.history_cases!.find((c) => c.id === "NL")!;
    return applyCommand(m, "historyCase.set", { oldId: "NL", historyCase: { ...nl, ...patch } });
  };

  it("refuses every invalid direct-history solution control matching solver/src/check/history.rs", () => {
    const m = base();
    const mh = m.history_cases!.find((c) => c.id === "MH")!;
    const lin = m.history_cases!.find((c) => c.id === "LIN")!;

    // Modal history refuses direct-only solution controls.
    for (const patch of [
      { factor: "kept" as const },
      { iterations: { newton: 40 } },
      { line_search: { trials: 20 } },
      { on_no_balance: "stop" as const },
    ]) {
      refused(() => applyCommand(m, "historyCase.set", { oldId: "MH", historyCase: { ...mh, ...patch } }), "err.hcDirectOnlyField");
    }

    // Linear direct history refuses nonlinear-only solution controls, but iterations.constant comes first.
    refused(
      () => applyCommand(m, "historyCase.set", { oldId: "LIN", historyCase: { ...lin, iterations: { constant: 10 } as unknown as HistoryCase["iterations"] } }),
      "err.hcIterationsConstant",
    );
    for (const patch of [
      { factor: "exact" as const },
      { iterations: { newton: 40 } },
      { line_search: { trials: 20 } },
      { on_no_balance: "stop" as const },
    ]) {
      refused(() => applyCommand(m, "historyCase.set", { oldId: "LIN", historyCase: { ...lin, ...patch } }), "err.hcControlNeedsNonlinear");
    }

    // Nonlinear direct history: malformed values.
    refused(() => editNl({ factor: "auto" as unknown as "exact" }), "err.hcFactor");
    refused(() => editNl({ tolerance: 0 }), "err.hcTolerance");
    refused(() => editNl({ tolerance: -1e-4 }), "err.hcTolerance");
    refused(() => editNl({ substeps: { min: 0 } }), "err.hcSubstepsOrder");
    refused(() => editNl({ substeps: { max: 0.005, min: 0.01 } }), "err.hcSubstepsOrder");
    refused(() => editNl({ iterations: { newton: 0 } }), "err.hcIterationsPositive");
    refused(() => editNl({ iterations: { stall: -2 } }), "err.hcIterationsPositive");
    // iterations.constant is refused for any value and any factor (before other messages).
    refused(() => editNl({ factor: "kept", iterations: { constant: 0 } as unknown as HistoryCase["iterations"] }), "err.hcIterationsConstant");
    refused(() => editNl({ factor: "kept", iterations: { constant: 10 } as unknown as HistoryCase["iterations"] }), "err.hcIterationsConstant");
    refused(() => editNl({ iterations: { constant: 10 } as unknown as HistoryCase["iterations"] }), "err.hcIterationsConstant");
    refused(() => editNl({ factor: "exact", iterations: { constant: 10 } as unknown as HistoryCase["iterations"] }), "err.hcIterationsConstant");
    refused(() => editNl({ line_search: { trials: 0 } }), "err.hcLineSearchTrials");
    refused(() => editNl({ line_search: { tolerance: "off" as unknown as number } }), "err.hcLineSearchOff");
    refused(() => editNl({ line_search: { tolerance: 0 } }), "err.hcLineSearchTolerance");
    refused(() => editNl({ line_search: { tolerance: 1 } }), "err.hcLineSearchTolerance");
    refused(() => editNl({ on_no_balance: "carry" as unknown as "stop" }), "err.hcOnNoBalanceShape");
    refused(() => editNl({ on_no_balance: { action: "carry", limit: 0, in_a_row: 20 } }), "err.hcOnNoBalanceLimit");
    refused(() => editNl({ on_no_balance: { action: "carry", limit: 0.01, in_a_row: 0 } }), "err.hcOnNoBalanceInARow");
  });

  it("round-trips accepted solution controls through saved file and makes no-change Apply a no-op", () => {
    const updated = editNl({
      factor: "kept",
      tolerance: 1e-4,
      substeps: { max: 0.005, min: 1e-6 },
      iterations: { newton: 40, stall: 4 },
      line_search: { trials: 20, tolerance: 0.1 },
      on_no_balance: { action: "carry", limit: 0.01, in_a_row: 20 },
    });
    expect(fileFormat(updated)).toBe(5);
    const saved = savedFile(normalizeModel(updated), "direct-controls");
    const nl = saved.history_cases!.find((c) => c.id === "NL")!;
    expect(nl.factor).toBe("kept");
    expect(nl.tolerance).toBe(1e-4);
    expect(nl.substeps).toEqual({ max: 0.005, min: 1e-6 });
    expect(nl.iterations).toEqual({ newton: 40, stall: 4 });
    expect(nl.line_search).toEqual({ trials: 20, tolerance: 0.1 });
    expect(nl.on_no_balance).toEqual({ action: "carry", limit: 0.01, in_a_row: 20 });

    // Re-applying with identical values is a no-op (exact same model reference).
    const reopened = normalizeModel(saved);
    const same = applyCommand(reopened, "historyCase.set", {
      oldId: "NL",
      historyCase: reopened.history_cases!.find((c) => c.id === "NL")!,
    });
    expect(same).toBe(reopened);
  });
});

describe("nonlinear static solution controls", () => {
  const editG = (nlPatch: NonNullable<LoadCase["nonlinear"]>) => {
    const m = base();
    const g = m.load_cases.find((c) => c.id === "G")!;
    return applyCommand(m, "loadCase.set", { oldId: "G", loadCase: { ...g, nonlinear: { ...g.nonlinear, ...nlPatch } } });
  };

  it("refuses invalid tolerance, iterations and events matching solver/src/check/nonlinear.rs", () => {
    refused(() => editG({ tolerance: 0 }), "err.nlTolerance");
    refused(() => editG({ tolerance: -1e-4 }), "err.nlTolerance");
    refused(() => editG({ iterations: { constant: 0 } }), "err.nlIterationsPositive");
    refused(() => editG({ iterations: { newton: 0 } }), "err.nlIterationsPositive");
    refused(() => editG({ iterations: { stall: -1 } }), "err.nlIterationsPositive");
    refused(() => editG({ events: "auto" as unknown as "on" }), "err.nlEvents");
  });

  it("round-trips accepted controls, sets format 5, and makes no-change Apply a no-op", () => {
    const updated = editG({
      events: "off",
      tolerance: 1e-4,
      iterations: { constant: 10, newton: 40, stall: 4 },
    });
    expect(fileFormat(updated)).toBe(5);
    const saved = savedFile(normalizeModel(updated), "nl-static-controls");
    const g = saved.load_cases.find((c) => c.id === "G")!;
    expect(g.nonlinear).toEqual({
      events: "off",
      tolerance: 1e-4,
      iterations: { constant: 10, newton: 40, stall: 4 },
    });

    const reopened = normalizeModel(saved);
    const same = applyCommand(reopened, "loadCase.set", {
      oldId: "G",
      loadCase: reopened.load_cases.find((c) => c.id === "G")!,
    });
    expect(same).toBe(reopened);
  });
});

describe("old-file stripping on read (direct histories) and Indonesian labels", () => {
  afterEach(() => {
    setLang("en");
  });

  it("strips iterations.constant and line_search.tolerance='off' on direct histories, leaves static untouched, marks dirty, and shows one sticky notice", () => {
    const raw = {
      version: 5,
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }],
      frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      supports: [{ node: "1", fix: "fixed" }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [
        {
          id: "G",
          loads: [{ pattern: "DEAD", scale: 1 }],
          nonlinear: { iterations: { constant: 10, newton: 40 } },
        },
      ],
      time_functions: [{ id: "TF", dt: 0.01, values: [0, 1, 0] }],
      history_cases: [
        {
          id: "DH_OLD",
          type: "direct",
          nonlinear: true,
          factor: "kept",
          iterations: { constant: 10, newton: 40 },
          line_search: { tolerance: "off" },
          loads: [{ dir: "X", function: "TF" }],
          steps: { count: 10, dt: 0.01 },
        },
      ],
    };

    const opened = normalizeModel(raw);
    useStore.getState().load(opened, "old.osab", null);
    const st = useStore.getState();

    // History stripped cleanly; static case untouched.
    const dh = st.model.history_cases!.find((c) => c.id === "DH_OLD")!;
    expect(dh.iterations).toEqual({ newton: 40 });
    expect(dh.line_search).toBeUndefined();
    const lc = st.model.load_cases.find((c) => c.id === "G")!;
    expect(lc.nonlinear?.iterations).toEqual({ constant: 10, newton: 40 });

    // Sticky notice shown once and model marked dirty.
    expect(st.dirty).toBe(true);
    expect(st.notice?.sticky).toBe(true);
    expect(st.notice?.text).toContain("DH_OLD");
    expect(st.notice?.text).toContain("constant-stiffness iterations");
    expect(st.notice?.text).toContain("line search set to off");

    // Saved and opened again: no notice, not dirty.
    const saved = savedFile(st.model, "cleaned");
    useStore.getState().load(normalizeModel(saved), "cleaned.osab", null);
    expect(useStore.getState().notice).toBeNull();
    expect(useStore.getState().dirty).toBe(false);
  });

  it("names only what was actually left out and caps listed case names at five", () => {
    const mk = (history_cases: unknown[]) => ({
      version: 5,
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }],
      frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      supports: [{ node: "1", fix: "fixed" }],
      time_functions: [{ id: "TF", dt: 0.01, values: [0, 1, 0] }],
      history_cases,
    });

    // Only constant-stiffness stripped.
    useStore.getState().load(
      normalizeModel(
        mk([
          {
            id: "H1",
            type: "direct",
            nonlinear: true,
            iterations: { constant: 5 },
            loads: [{ dir: "X", function: "TF" }],
            steps: { count: 5, dt: 0.01 },
          },
        ]),
      ),
      "c-only.osab",
      null,
    );
    expect(useStore.getState().model.history_cases![0].iterations).toBeUndefined();
    expect(useStore.getState().notice?.text).toContain("constant-stiffness iterations");
    expect(useStore.getState().notice?.text).not.toContain("line search");

    // Only line_search.tolerance = "off" stripped, across 6 histories -> 5 names + count.
    const six = Array.from({ length: 6 }, (_, i) => ({
      id: `H${i + 1}`,
      type: "direct",
      nonlinear: true,
      line_search: { tolerance: "off", trials: 12 },
      loads: [{ dir: "X", function: "TF" }],
      steps: { count: 5, dt: 0.01 },
    }));
    useStore.getState().load(normalizeModel(mk(six)), "ls-only.osab", null);
    expect(useStore.getState().model.history_cases![0].line_search).toEqual({ trials: 12 });
    expect(useStore.getState().notice?.text).toContain("H1, H2, H3, H4, H5 (6)");
    expect(useStore.getState().notice?.text).toContain("line search set to off");
    expect(useStore.getState().notice?.text).not.toContain("constant-stiffness");
  });

  it("provides Indonesian labels for all solver-options texts", () => {
    setLang("id");
    expect(t("hc.factorKept")).toContain("matriks baru");
    expect(t("hc.substepsHint")).toContain("1/128");
    expect(t("err.hcIterationsConstant", { id: "H1" })).toContain("statik");
    expect(t("err.hcLineSearchOff", { id: "H1" })).toContain("0,1");
    expect(t("msg.historyStrippedBoth", { list: "H1" })).toContain("kekakuan konstan");
    expect(t("msg.historyStrippedBoth", { list: "H1" })).toContain("pencarian garis");
    expect(t("msg.historyStrippedConstant", { list: "H1" })).not.toContain("pencarian garis");
    expect(t("msg.historyStrippedLineSearch", { list: "H1" })).not.toContain("kekakuan konstan");
    expect(t("lc.saveHint")).toContain("beban terbesar");
    expect(t("md2.restartEveryHint")).toContain("versi aplikasi");
  });
});
