// A check that found nothing to check never reads "OK": the tables and the workbook give its own status with
// the reason, a line above the tables names it, and answers without such a check keep their columns.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import { normalizeModel } from "../model/ops";
import type { AcceptanceResults, Model, Results } from "../model/types";
import { buildResultsScene } from "../scene/buildResultsScene";
import { buildAcceptanceTables } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";

const fixture = (name: string) => JSON.parse(readFileSync(fileURLToPath(new URL(`../ui/tables/__fixtures__/${name}.json`, import.meta.url)), "utf8"));

const model = (): Model => normalizeModel({ units: { force: "kN", length: "m" }, limit_states: [{ id: "CP" }, { id: "LS" }] });

/** Checks that found nothing, each with the engine's reason, and one with a value. */
const answer = (): AcceptanceResults => {
  const empty: [string, string, string, string][] = [
    ["parts", "components", "no-limit", "no component has a limit for LS"],
    ["drifts", "story_drift", "no-stories", "the model has no stories"],
  ];
  const head = (id: string, quantity: string) => ({ id, quantity, over: "MEAN", statistic: "max", ...(quantity === "components" ? { limit_state: "LS" } : {}) });
  const nothing = empty.map(([id, quantity, code, text]) => ({ ...head(id, quantity), status: "nothing_to_check", why: { code, text }, above_one: 0 }));
  return {
    checks: [...nothing, { ...head("with value", "story_drift"), status: "ok", largest_ratio: 0.5, above_one: 0 }],
    cases: [],
    bands: [{ over: "MEAN", status: "nothing_to_check", why: { code: "no-limits", text: "no component has a limit" } }],
    summary: {
      checks: [...nothing.map((c) => ({ ...c, total: 0 })), { ...head("with value", "story_drift"), status: "ok", total: 2, largest_ratio: 0.5, above_one: 0 }],
      drift_profiles: [{ check: "drifts", over: "MEAN", statistic: "max", limit: 0.02, status: "nothing_to_check", stories: [] }],
      records: [{ case: "EQ1", finished: true, status: "ok" }],
    },
  } as unknown as AcceptanceResults;
};

const WORDS = {
  en: {
    status: "Nothing to check",
    why: ["no component has a limit for LS", "the model has no stories"],
    bands: "no component has a limit",
  },
  id: {
    status: "Tidak ada yang diperiksa",
    why: ["tidak ada komponen dengan batas untuk LS", "model tidak memiliki tingkat"],
    bands: "tidak ada komponen dengan batas",
  },
} as const;

afterEach(() => setLang("en"));

describe.each(["en", "id"] as const)("checks with nothing to check (%s)", (lang) => {
  const words = WORDS[lang];

  it("have their own status and the reason in the Summary and Checks tables", () => {
    setLang(lang);
    const b = buildAcceptanceTables(answer(), model(), modelUnits(model()));
    for (const table of [b.summaryChecks, b.checks]) {
      const status = table.head.indexOf(t("col.status"));
      const ratio = table.head.indexOf(t("col.largestRatio"));
      expect(table.head.at(-1)).toBe(t("col.note"));
      expect(table.rows.map((r) => r[status])).toEqual([...words.why.map(() => words.status), t("acc.status.ok")]);
      expect(table.rows.map((r) => r.at(-1))).toEqual([...words.why, ""]);
      expect(table.rows.map((r) => r[ratio])).toEqual(["", "", 0.5]);
      expect(table.rows.every((r) => r.length === table.head.length)).toBe(true);
    }
  });

  it("are named in a line above the tables, and so is a set without bands in its table", () => {
    setLang(lang);
    const b = buildAcceptanceTables(answer(), model(), modelUnits(model()));
    for (const [k, id] of ["parts", "drifts"].entries()) expect(b.nothingNote).toContain(`${id} (${words.why[k]})`);
    expect(b.nothingNote).not.toContain("with value");
    expect(b.bands.rows).toHaveLength(1);
    expect(b.bands.rows[0]).toEqual(expect.arrayContaining([words.status, words.bands]));
  });

  it("have their own words in the legend of the hinge states", () => {
    setLang(lang);
    const m = normalizeModel(fixture("acceptance-force-model"));
    m.limit_states = [{ id: "CP" }];
    const results = { cases: [{ id: "TH1", kind: "nonlinear", joints: [], frames: [] }] } as unknown as Results;
    const { hingeLegend } = buildResultsScene(m, results, { mode: "hinges", caseId: "TH1", view: { kind: "3d" }, hingeBand: { over: "MEAN", stat: "mean" }, acceptance: answer() } as never);
    expect(hingeLegend?.map((l) => l.label)).toEqual([words.status]);
  });
});

describe("answers without such a check", () => {
  it("keep their columns and have no line above the tables", () => {
    const m = normalizeModel(fixture("acceptance-force-model"));
    const b = buildAcceptanceTables(fixture("acceptance-force"), m, modelUnits(m));
    expect(b.nothingNote).toBeUndefined();
    expect(b.summaryChecks.head).not.toContain(t("col.note"));
    expect(b.checks.head).not.toContain(t("col.note"));
  });

  it("show the engine's own words for a reason the app does not know", () => {
    const acc = answer();
    acc.checks[0].why = { code: "new", text: "something else" };
    expect(buildAcceptanceTables(acc, model(), modelUnits(model())).checks.rows[0].at(-1)).toBe("something else");
  });
});
