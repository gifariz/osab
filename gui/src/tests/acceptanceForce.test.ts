// A3 force-controlled acceptance checks and A4 acceptance summary:
// solver refusal mirroring, spreadsheet paste, lossless round-trip / no-op Apply,
// real engine fixture table rendering, and Indonesian labels.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import { modelStoryIds, setAcceptance } from "../model/ops";
import { EditError } from "../model/ops/shared";
import type { AcceptanceCheck, AcceptanceResults, Model } from "../model/types";
import { buildAcceptanceEdit, initAcceptanceDraft, parsePierPaste } from "../ui/dialogs/AcceptanceDialog";
import { buildAcceptanceTables } from "../ui/tables/tableData";
import { modelUnits } from "../units/display";

const fixturesDir = resolve(__dirname, "../ui/tables/__fixtures__");
const forceModel = JSON.parse(readFileSync(resolve(fixturesDir, "acceptance-force-model.json"), "utf8")) as Model;
const forceResults = JSON.parse(readFileSync(resolve(fixturesDir, "acceptance-force.json"), "utf8")) as AcceptanceResults;

function expectEditError(fn: () => unknown, key: string) {
  try {
    fn();
    throw new Error(`Expected EditError(${key}), but succeeded`);
  } catch (e) {
    expect(e).toBeInstanceOf(EditError);
    expect((e as EditError).key).toBe(key);
  }
}

afterEach(() => {
  setLang("en");
});

describe("A3 force acceptance checks: validation & refusals", () => {
  const baseCheck = (): AcceptanceCheck => ({
    id: "CHK_V2",
    quantity: "force",
    force: "V2",
    at: "bottom",
    gamma: 1.3,
    phi: 0.75,
    factor_on: "earthquake",
    piers: [
      { pier: "P1", story: "S1", capacity: 120 },
      { pier: "P2", story: "S1", capacity: 150 },
    ],
    over: "MEAN_SET",
    statistic: "mean",
  });

  it("accepts a valid two-pier force check and preserves key order & no-op Apply", () => {
    const m1 = setAcceptance(forceModel, {
      limit_states: forceModel.limit_states ?? [],
      checks: forceModel.acceptance?.checks ?? [],
    });
    expect(m1).toBe(forceModel);

    const { draft } = initAcceptanceDraft(forceModel);
    const edit = buildAcceptanceEdit(draft);
    const m2 = setAcceptance(forceModel, edit);
    expect(m2).toBe(forceModel);
    expect(Object.keys(m2.acceptance!.checks![0])).toEqual(Object.keys(forceModel.acceptance!.checks![0]));
  });

  it("mirrors solver refusals for force check fields", () => {
    const run = (ch: AcceptanceCheck, m: Model = forceModel) => setAcceptance(m, { limit_states: [], checks: [ch] });

    expectEditError(() => run({ ...baseCheck(), at: "end" }), "err.accAtEndForce");
    expectEditError(() => run({ ...baseCheck(), gamma: 0 }), "err.accGamma");
    expectEditError(() => run({ ...baseCheck(), phi: -0.5 }), "err.accPhi");
    expectEditError(() => run({ ...baseCheck(), piers: [], targets: [] }), "err.accForceNeedsTargets");
    expectEditError(() => run({ ...baseCheck(), force: "FX" }), "err.accForceUnknown");
    expectEditError(() => run({ ...baseCheck(), force: undefined }), "err.accPiersNeedForce");
    expectEditError(() => run({ ...baseCheck(), at: undefined }), "err.accPiersNeedAt");
    expectEditError(
      () =>
        run({
          ...baseCheck(),
          piers: [
            { pier: "P1", story: "S1", capacity: 100 },
            { pier: "P1", story: "S1", capacity: 200 },
          ],
        }),
      "err.accDupPier",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [{ pier: "NO_PIER", story: "S1", capacity: 100 }] }),
      "err.accUnknownPier",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [{ pier: "P1", story: "NO_STORY", capacity: 100 }] }),
      "err.accUnknownStory",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [{ pier: "P1", story: "S1", capacity: 0 }] }),
      "err.accCapacity",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [{ pier: "P1", story: "S1", capacity: { from: "ACI318" } }] }),
      "err.accCapacityFrom",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [], targets: [{ link: "L99", direction: "U1", capacity: 100 }] }),
      "err.accUnknownLink",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [], targets: [{ frame: "F99", station: 0, force: "V2", capacity: 100 }] }),
      "err.accUnknownFrame",
    );
    expectEditError(
      () => run({ ...baseCheck(), piers: [], targets: [{ wall: "W1", force: "V2", capacity: 100 }] }),
      "err.accWallShearNotBuilt",
    );

    // Record without continue_from -> no gravity case.
    const noGrav: Model = {
      ...forceModel,
      history_cases: forceModel.history_cases!.map((h) => ({ ...h, continue_from: undefined })),
    };
    expectEditError(() => run(baseCheck(), noGrav), "err.accNoGravity");

    // Two records continuing different gravity cases.
    const diffGrav: Model = {
      ...forceModel,
      load_cases: [
        ...forceModel.load_cases,
        { id: "GRAV2", loads: [{ pattern: "DEAD", scale: 1.0 }], nonlinear: {} },
      ],
      history_cases: [
        ...forceModel.history_cases!,
        { ...forceModel.history_cases![0], id: "TH2", continue_from: "GRAV2" },
      ],
      load_combinations: [
        {
          id: "MEAN_SET",
          type: "mean",
          of: "peaks",
          items: [
            { case: "TH1", scale: 1.0 },
            { case: "TH2", scale: 1.0 },
          ],
        },
      ],
    };
    expectEditError(() => run(baseCheck(), diffGrav), "err.accDiffGravity");
  });

  it("refuses a strength factor above 1, a story without the pier's walls and a station that is none", () => {
    const run = (ch: AcceptanceCheck, m: Model = forceModel) => setAcceptance(m, { limit_states: [], checks: [ch] });
    expect(run({ ...baseCheck(), phi: 1 }).acceptance?.checks?.[0].phi).toBe(1);
    expectEditError(() => run({ ...baseCheck(), phi: 1.01 }), "err.accPhi");
    expect(t("err.accPhi", { id: "C" })).toContain("at most 1");

    // The base has no pier: its walls end at the story above. Neither has a story above them, nor a floor's label.
    const pier = (story: string, m: Model = forceModel) => run({ ...baseCheck(), piers: [{ pier: "P1", story, capacity: 100 }] }, m);
    expect(pier("S1").acceptance?.checks?.[0].piers).toHaveLength(1);
    expectEditError(() => pier("BASE"), "err.accPierNoCut");
    const taller = { ...forceModel, stories: [...forceModel.stories!, { id: "S2", z: 6 }] };
    expectEditError(() => pier("S2", taller), "err.accPierNoCut");
    const lying = { ...forceModel, nodes: forceModel.nodes.map((n) => (["3", "4"].includes(n.id) ? { ...n, y: 3, z: 0 } : n)) };
    expectEditError(() => pier("S1", lying), "err.accPierNoCut");
    // A column with the label has the pier too, a leaning one not.
    const frame = (nodes: [string, string]) => ({ ...lying, frames: [{ id: "C1", type: "frame", nodes, material: "C30", section: "R", pier: "P1" }] }) as unknown as Model;
    expect(pier("S1", frame(["5", "8"])).acceptance?.checks?.[0].piers).toHaveLength(1);
    expectEditError(() => pier("S1", frame(["5", "7"])), "err.accPierNoCut");

    const framed = { ...forceModel, frames: [{ id: "F1", type: "frame", nodes: ["5", "8"], material: "C30", section: "R" }] } as unknown as Model;
    const station = (station: number) => run({ ...baseCheck(), force: undefined, at: undefined, piers: [], targets: [{ frame: "F1", station, force: "V2", capacity: 100 }] }, framed);
    expect(station(2).acceptance?.checks?.[0].targets).toHaveLength(1);
    for (const wrong of [-1, 1.5, Number.NaN]) expectEditError(() => station(wrong), "err.accStation");
    // What is typed for the station arrives as it is: nothing readable is not station 0.
    const { draft } = initAcceptanceDraft(station(2));
    for (const [typed, want] of [["3", 3], [" 0 ", 0], ["", Number.NaN], ["2.5", 2.5], ["2x", Number.NaN], ["-1", -1]] as const) {
      draft.checks[0].targets[0].stationText = typed;
      expect(buildAcceptanceEdit(draft).checks[0].targets![0]).toMatchObject({ station: want });
    }
  });

  it("takes the stories of a model drawn in the app, which its grid keeps", () => {
    const { stories, ...rest } = forceModel;
    const drawn = { ...rest, gui: { grid: { x: [], y: [], stories: stories!.map((s) => ({ label: s.id, z: s.z })) } } } as unknown as Model;
    expect(modelStoryIds(drawn)).toEqual(["BASE", "S1"]);
    expect(setAcceptance(drawn, { limit_states: [], checks: [{ ...baseCheck(), gamma: 1.2 }] }).acceptance?.checks?.[0].gamma).toBe(1.2);
  });

  it("parses spreadsheet-pasted pier lists (tabs, commas, optional header)", () => {
    const pasted = "Pier\tStory\tCapacity\nP1\tS1\t120\nP2\tS1\t150\n";
    expect(parsePierPaste(pasted)).toEqual([
      { pier: "P1", story: "S1", capacityText: "120" },
      { pier: "P2", story: "S1", capacityText: "150" },
    ]);

    const csv = "P1,S1,120.5\nP2,S1,150.25";
    expect(parsePierPaste(csv)).toEqual([
      { pier: "P1", story: "S1", capacityText: "120.5" },
      { pier: "P2", story: "S1", capacityText: "150.25" },
    ]);
  });
});

describe("A3 & A4 acceptance tables from real engine fixture", () => {
  const U = modelUnits(forceModel);

  it("renders force checks and A4 summary (checks, drift profiles, records) matching engine acceptance.json", () => {
    expect(forceResults.summary).toBeDefined();
    const tables = buildAcceptanceTables(forceResults, forceModel, U);

    // Force checks table
    const forceCheck = forceResults.checks.find((c) => c.id === "CHK_SHEAR")!;
    expect(forceCheck.forces).toHaveLength(2);
    expect(tables.forces.rows).toHaveLength(2);
    expect(tables.forces.rows[0][0]).toBe("CHK_SHEAR");
    expect(tables.forces.rows[0][1]).toBe("Pier");
    expect(tables.forces.rows[0][2]).toBe("P1");
    expect(tables.forces.rows[0][3]).toBe("S1");
    expect(tables.forces.rows[0][4]).toBe("Bottom");
    expect(tables.forces.rows[0][5]).toBe("V2");
    expect(tables.forces.rows[0][6]).toBeCloseTo(forceCheck.forces![0].gravity, 6);
    expect(tables.forces.rows[0][7]).toBeCloseTo(forceCheck.forces![0].demand, 6);
    expect(tables.forces.rows[0][8]).toBeCloseTo(forceCheck.forces![0].capacity, 6);
    expect(tables.forces.rows[0][9]).toBe("kN");
    expect(tables.forces.rows[0][10]).toBeCloseTo(forceCheck.forces![0].usage_ratio, 6);
    expect(tables.forces.rows[1][2]).toBe("P2");
    expect(tables.forces.rows[1][10]).toBeCloseTo(forceCheck.forces![1].usage_ratio, 6);

    // A4 Summary Checks
    expect(tables.summaryChecks.rows).toHaveLength(forceResults.summary!.checks.length);
    const sumShear = forceResults.summary!.checks[0];
    expect(tables.summaryChecks.rows[0][0]).toBe(sumShear.id);
    expect(tables.summaryChecks.rows[0][6]).toBe(sumShear.total);
    expect(tables.summaryChecks.rows[0][7]).toBe(sumShear.above_one);
    expect(tables.summaryChecks.rows[0][8]).toBeCloseTo(sumShear.largest_ratio!, 6);
    expect(tables.summaryChecks.rows[0][9]).toBe(sumShear.governing!.target);

    // A4 Drift Profiles
    expect(tables.driftProfiles.rows.length).toBeGreaterThan(0);
    expect(tables.driftProfiles.head).toContain("TH1");
    const firstDp = forceResults.summary!.drift_profiles[0].stories[0];
    expect(tables.driftProfiles.rows[0][3]).toBe(firstDp.story);
    expect(tables.driftProfiles.rows[0][5]).toBeCloseTo(firstDp.demand, 8);

    // A4 Records
    expect(tables.records.rows).toHaveLength(forceResults.summary!.records.length);
    expect(tables.records.rows[0][0]).toBe("TH1");
    expect(tables.records.rows[0][1]).toBe("Yes");
    expect(tables.records.rows[0][2]).toBe("OK");
  });

  it("renders Indonesian labels for A3 force checks and A4 summary", () => {
    setLang("id");
    const tables = buildAcceptanceTables(forceResults, forceModel, U);
    expect(t("tbl.acceptanceSummary")).toBe("Ringkasan");
    expect(t("tbl.acceptanceForces")).toBe("Pemeriksaan Gaya");
    expect(t("tbl.acceptanceDriftProfiles")).toBe("Profil Simpangan Tingkat");
    expect(t("tbl.acceptanceRecords")).toBe("Rekaman");
    expect(tables.forces.rows[0][1]).toBe("Pilar");
    expect(tables.forces.rows[0][4]).toBe("Bawah");
    expect(tables.records.rows[0][1]).toBe("Ya");
  });
});


