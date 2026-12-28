// No edit leaves a name behind that nothing has any more: such a file could not be read again, or a check would lose
// its combination without a word. One model names every case, combination, motion and
// record set wherever a file can; each is renamed and deleted in turn, and the written model searched for the old name.

import { describe, expect, it } from "vitest";

import { normalizeModel } from "../model/ops";
import { deleteCombination, deleteLoadCase, setLoadCase, upsertCombination } from "../model/ops/cases";
import { deleteModalCase, setModalCase } from "../model/ops/caseSet";
import { deleteBucklingCase, deleteGroundMotion, deleteHistoryCase, deleteRecordSet, makeSetCombinations, setBucklingCase, setGroundMotion, setHistoryCase, setRecordSet } from "../model/ops/time";
import { deleteSpectrumCase, setSpectrumCase } from "../model/spectrum";
import type { Model } from "../model/types";
import { loadCombinationsTableDef } from "../model/tables/loadCombinations";
import type { TableError } from "../model/tables/types";

const model = (): Model =>
  normalizeModel({
    load_patterns: [{ id: "DEAD", type: "dead" }],
    load_cases: [{ id: "G1", loads: [{ pattern: "DEAD", scale: 1 }] }, { id: "G2", loads: [{ pattern: "DEAD", scale: 2 }] }],
    modal_cases: [{ id: "MODAL1", modes: 3 }, { id: "MODAL2", modes: 3 }],
    spectrum_functions: [{ id: "MCE", points: [[0, 1], [10, 1]] }],
    spectrum_cases: [{ id: "SPEC1", loads: [{ dir: "U1", function: "MCE", scale: 9.8 }], modal: "MODAL2" }],
    buckling_cases: [{ id: "BUCK1", loads: [{ pattern: "DEAD", scale: 1 }], modes: 3 }],
    time_functions: [{ id: "A1", dt: 0.01, values: [0, 1, 0] }],
    ground_motions: [{ id: "GM1", h1: "A1" }],
    history_cases: [{ id: "TH1", type: "modal", loads: [{ motion: "GM1" }], steps: { count: 2, dt: 0.01 }, modal: "MODAL2" }],
    load_combinations: [
      { id: "ADD1", type: "linear-add", items: [{ case: "G1", scale: 1 }, { case: "TH1", scale: 1 }] },
      { id: "MEAN1", type: "mean", of: "peaks", items: [{ combo: "ADD1", scale: 1 }] },
      { id: "SPARE1", type: "linear-add", items: [{ case: "G1", scale: 1 }] },
    ],
    record_sets: [{ id: "SET1", motions: ["GM1"], target: { function: "MCE", scale: 9.8 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.4, 7.2], ratio: 0.9, mean: "MEAN1" }],
    acceptance: { checks: [{ id: "drift", quantity: "story_drift", limit: 0.02, over: "MEAN1", statistic: "mean" }] },
    cracking: { cover_top: 0.03, cover_bottom: 0.03, bar_diameter: 0.013, designed: { combos: ["G2", "SPARE1"], fy: 4e8 } },
    not_run: ["G2", "BUCK1", "SPEC1", "MODAL1"],
  } as never);

const names = (m: Model, name: string) => JSON.stringify(m).split(`"${name}"`).length - 1;
const at = <T extends { id: string }>(list: T[] | undefined, id: string): T => list!.find((x) => x.id === id)!;

/** Each kind of thing with a name: how it is renamed and how deleted. */
const KINDS: [string, (m: Model, to: string) => Model, (m: Model) => Model][] = [
  ["G1", (m, id) => setLoadCase(m, "G1", { ...at(m.load_cases, "G1"), id }), (m) => deleteLoadCase(m, "G1")],
  ["G2", (m, id) => setLoadCase(m, "G2", { ...at(m.load_cases, "G2"), id }), (m) => deleteLoadCase(m, "G2")],
  ["MODAL1", (m, id) => setModalCase(m, "MODAL1", { ...at(m.modal_cases, "MODAL1"), id }), (m) => deleteModalCase(m, "MODAL1")],
  ["MODAL2", (m, id) => setModalCase(m, "MODAL2", { ...at(m.modal_cases, "MODAL2"), id }), (m) => deleteModalCase(m, "MODAL2")],
  ["SPEC1", (m, id) => setSpectrumCase(m, "SPEC1", { ...at(m.spectrum_cases, "SPEC1"), id }), (m) => deleteSpectrumCase(m, "SPEC1")],
  ["BUCK1", (m, id) => setBucklingCase(m, "BUCK1", { ...at(m.buckling_cases, "BUCK1"), id }), (m) => deleteBucklingCase(m, "BUCK1")],
  ["TH1", (m, id) => setHistoryCase(m, "TH1", { ...at(m.history_cases, "TH1"), id }), (m) => deleteHistoryCase(m, "TH1")],
  ["GM1", (m, id) => setGroundMotion(m, "GM1", { ...at(m.ground_motions, "GM1"), id }), (m) => deleteGroundMotion(m, "GM1")],
  ["ADD1", (m, id) => upsertCombination(m, "ADD1", { ...at(m.load_combinations, "ADD1"), id }), (m) => deleteCombination(m, "ADD1")],
  ["MEAN1", (m, id) => upsertCombination(m, "MEAN1", { ...at(m.load_combinations, "MEAN1"), id }), (m) => deleteCombination(m, "MEAN1")],
  ["SPARE1", (m, id) => upsertCombination(m, "SPARE1", { ...at(m.load_combinations, "SPARE1"), id }), (m) => deleteCombination(m, "SPARE1")],
  ["SET1", (m, id) => setRecordSet(m, "SET1", { ...at(m.record_sets, "SET1"), id }), (m) => deleteRecordSet(m, "SET1")],
];

/** Every acceptance check is over a record set's mean combination: the solver reads no other model. */
const sound = (m: Model) => {
  const means = (m.record_sets ?? []).map((s) => s.mean);
  for (const c of m.acceptance?.checks ?? []) expect(means).toContain(c.over);
  for (const s of m.record_sets ?? []) if (s.mean !== undefined) expect(m.load_combinations.find((c) => c.id === s.mean)?.type).toBe("mean");
};

describe("names nothing has any more", () => {
  it.each(KINDS)("%s renamed: every place that names it follows", (name, rename) => {
    const before = model();
    const after = rename(before, "Other");
    expect(names(before, name)).toBeGreaterThan(0);
    expect(names(after, name)).toBe(0);
    expect(names(after, "Other")).toBe(names(before, name));
    sound(after);
  });

  it.each(KINDS)("%s deleted: refused while something needs it, else named nowhere", (name, _, remove) => {
    const before = model();
    let after = before;
    try {
      after = remove(before);
    } catch (e) {
      expect((e as { key?: string }).key).toMatch(/^err\./);
      return;
    }
    expect(names(after, name)).toBe(0);
    sound(after);
  });
});

describe("the mean combination of a record set", () => {
  const over = (m: Model) => m.acceptance!.checks!.map((c) => c.over);

  it("renamed in the table: its checks and the design of cracked bars follow", () => {
    const m = structuredClone(model());
    const rows = loadCombinationsTableDef.rows!(m);
    const errors: TableError[] = [];
    const set = rows.filter((r) => r.values.id === "MEAN1" || r.values.id === "SPARE1").map((r) => ({ key: r.key, values: { ...r.values, id: `${r.values.id}-new` } }));
    loadCombinationsTableDef.apply!(m, { set, add: [], remove: [] } as never, errors);
    expect(errors).toEqual([]);
    expect(over(m)).toEqual(["MEAN1-new"]);
    expect(names(m, "MEAN1") + names(m, "SPARE1")).toBe(0);
    sound(m);
  });

  it("made again under another name: its checks are over the new one", () => {
    const made = (m: Model) => makeSetCombinations(m, { set: "SET1", gravity: "G1", cases: ["TH1"], mean: "MEAN2", of: "peaks" });
    sound(made(model()));
    expect(over(made(model()))).toEqual(["MEAN2"]);
    // Another set still has the earlier mean: the checks stay with it.
    const two = model();
    two.record_sets!.push({ ...two.record_sets![0], id: "SET2" });
    expect(over(made(two))).toEqual(["MEAN1"]);
    expect(deleteRecordSet(two, "SET1").record_sets!.map((s) => s.id)).toEqual(["SET2"]);
  });

  it("stays a mean, and the set's mean, while something needs it", () => {
    const m = model();
    const { of: _, ...mean } = at(m.load_combinations, "MEAN1");
    expect(() => upsertCombination(m, "MEAN1", { ...mean, type: "linear-add" })).toThrow("err.setMean");
    const { mean: __, ...set } = at(m.record_sets, "SET1");
    expect(() => setRecordSet(m, "SET1", set)).toThrow("err.setInUse");
    expect(() => deleteRecordSet(m, "SET1")).toThrow("err.setInUse");
    m.acceptance!.checks = [];
    expect(setRecordSet(m, "SET1", set).record_sets![0].mean).toBeUndefined();
    expect(deleteRecordSet(m, "SET1").record_sets).toBeUndefined();
  });
});
