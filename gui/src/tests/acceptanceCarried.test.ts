import { describe, expect, it } from "vitest";

import { setLang } from "../i18n";
import { normalizeModel } from "../model/ops";
import type { AcceptanceResults } from "../model/types/results";
import { modelUnits } from "../units/display";
import { buildAcceptanceTables } from "../ui/tables/tableData";

const baseModel = () => normalizeModel({ units: { force: "kN", length: "m" } });
const U = modelUnits(baseModel());

describe("C7 carried-substep reporting in Acceptance Ratios tables", () => {
  it("omits carried columns and banner when nothing was carried", () => {
    setLang("en");
    const acc: AcceptanceResults = {
      checks: [
        {
          id: "DRIFT",
          quantity: "story_drift",
          over: "REC",
          statistic: "max",
          limit: 0.02,
          status: "ok",
          largest_ratio: 0.5,
          above_one: 0,
          drifts: [{ story: "S1", dir: "X", node: "2", demand: 0.01, limit: 0.02, usage_ratio: 0.5, exceeds: false, governing_case: "EQ1" }],
        },
      ],
      cases: [],
      summary: {
        checks: [
          {
            id: "DRIFT",
            quantity: "story_drift",
            over: "REC",
            statistic: "max",
            status: "ok",
            total: 1,
            above_one: 0,
            largest_ratio: 0.5,
            governing: { target: "S1 X", demand: 0.01, usage_ratio: 0.5, governing_case: "EQ1" },
          },
        ],
        drift_profiles: [],
        records: [{ case: "EQ1", finished: true, status: "ok" }],
      },
    };
    const sub = buildAcceptanceTables(acc, baseModel(), U);
    expect(sub.carriedNote).toBeUndefined();
    expect(sub.drifts.head).not.toContain("Carried");
    expect(sub.summaryChecks.head).not.toContain("Carried");
    expect(sub.records.head).not.toContain("Carried");
    expect(sub.records.warnRows).toEqual([false]);
  });

  it("shows carried columns, warning flags, and banner in English and Indonesian when substeps were carried", () => {
    const carried = { carried_substeps: 3, largest_unbalance: 2.5e-2, energy_error: 4.1e-3 };
    const acc: AcceptanceResults = {
      checks: [
        {
          id: "DRIFT",
          quantity: "story_drift",
          over: "REC",
          statistic: "max",
          limit: 0.02,
          status: "ok",
          largest_ratio: 0.75,
          above_one: 0,
          drifts: [
            { story: "S1", dir: "X", node: "2", demand: 0.015, limit: 0.02, usage_ratio: 0.75, exceeds: false, governing_case: "EQ1", ...carried },
            { story: "S1", dir: "Y", node: "2", demand: 0.002, limit: 0.02, usage_ratio: 0.1, exceeds: false, governing_case: "EQ2" },
          ],
        },
      ],
      cases: [],
      summary: {
        checks: [
          {
            id: "DRIFT",
            quantity: "story_drift",
            over: "REC",
            statistic: "max",
            status: "ok",
            total: 2,
            above_one: 0,
            largest_ratio: 0.75,
            governing: { target: "S1 X", demand: 0.015, usage_ratio: 0.75, governing_case: "EQ1", ...carried },
          },
        ],
        drift_profiles: [],
        records: [
          { case: "EQ1", finished: true, status: "ok", ...carried },
          { case: "EQ2", finished: true, status: "ok" },
        ],
      },
    };

    setLang("en");
    const en = buildAcceptanceTables(acc, baseModel(), U);
    expect(en.carriedNote).toContain("EQ1: 3 carried");
    expect(en.carriedNote).toContain("2.500e-2");
    expect(en.carriedNote).toContain("4.100e-3");
    expect(en.drifts.head.slice(-3)).toEqual(["Carried", "Largest unbalance", "Energy error"]);
    expect(en.drifts.rows[0].slice(-3)).toEqual([3, "2.500e-2", "4.100e-3"]);
    expect(en.drifts.rows[1].slice(-3)).toEqual(["", "", ""]);
    expect(en.summaryChecks.head.slice(-3)).toEqual(["Carried", "Largest unbalance", "Energy error"]);
    expect(en.summaryChecks.rows[0].slice(-3)).toEqual([3, "2.500e-2", "4.100e-3"]);
    expect(en.records.head).toContain("Carried");
    expect(en.records.warnRows).toEqual([true, false]);

    setLang("id");
    const id = buildAcceptanceTables(acc, baseModel(), U);
    expect(id.carriedNote).toContain("Sublangkah dibawa tanpa keseimbangan:");
    expect(id.carriedNote).toContain("EQ1: 3 dibawa");
    expect(id.drifts.head.slice(-3)).toEqual(["Dibawa", "Ketidakseimbangan terbesar", "Galat energi"]);
    setLang("en");
  });
});
