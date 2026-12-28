// The case set in the app:
// several modal cases and named mass sources read as the file gives them, the single-form rule (the solver's
// `Model::tidy_case_set`), file format 3, the edits and their named commands, and the readers that see every
// modal case.

import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { firstModal, massSources, modalCases, modalOf, tidyCaseSet } from "../model/caseSet";
import { caseStatus } from "../model/caseStatus";
import { fileFormat } from "../model/io/normalize";
import {
  EditError, deleteLoadCase, deleteMassSource, deleteModalCase, finishedCases, namedMassSources, normalizeModel, resultsToDelete, runCaseIds,
  setLoadCase, setMassSource, setModalCase, setNamedMassSource, upsertLoadPattern,
} from "../model/ops";
import { setSpectrumCase } from "../model/spectrum";
import type { Model, Results } from "../model/types";

const refused = (f: () => unknown, key: string) => {
  let e: unknown;
  try {
    f();
  } catch (x) {
    e = x;
  }
  expect(e, key).toBeInstanceOf(EditError);
  expect((e as EditError).key).toBe(key);
  expect(editErrorText(e as EditError, "en")).not.toMatch(/^err\./);
  expect(editErrorText(e as EditError, "id")).not.toMatch(/^err\./);
};

const base = {
  load_patterns: [{ id: "DEAD", type: "dead" }, { id: "LIVE", type: "live" }],
  load_cases: [
    { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
    { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] },
    { id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
  ],
  spectrum_functions: [{ id: "F", points: [[0, 1], [1, 1]] }],
};

// An example of the format.
const caseSet = () =>
  normalizeModel({
    ...base,
    version: 3,
    mass_sources: [
      { id: "Seismic", loads: [{ pattern: "DEAD" }, { pattern: "LIVE", scale: 0.25 }] },
      { id: "Floor", lateral_only: false, lump_at_stories: false, loads: [{ pattern: "DEAD" }] },
    ],
    modal_cases: [
      { id: "Modal", modes: 12 },
      { id: "Modal-G", modes: 40, stiffness_from: "G", mass_source: "Seismic" },
      { id: "Modal-floor", modes: 30, mass_source: "Floor", stiffness: "unstressed" },
    ],
    spectrum_cases: [{ id: "RSX", modal: "Modal-G", loads: [{ dir: "X", function: "F", scale: 1 }] }, { id: "RSY", loads: [{ dir: "Y", function: "F", scale: 1 }] }],
  });

const plain = (): Model =>
  normalizeModel({ ...base, mass_source: { loads: [{ pattern: "DEAD", scale: 1 }] }, modal: { id: "Modal", modes: 12 } });

describe("reading and the single-form rule", () => {
  it("reads the lists, their fields and a spectrum case's modal case; the format is 3", () => {
    const m = caseSet();
    expect(m.modal).toBeUndefined();
    expect(m.mass_source).toBeUndefined();
    expect(modalCases(m).map((c) => c.id)).toEqual(["Modal", "Modal-G", "Modal-floor"]);
    expect(modalCases(m)[1]).toEqual({ id: "Modal-G", modes: 40, stiffness_from: "G", mass_source: "Seismic" });
    expect(modalCases(m)[2]).toEqual({ id: "Modal-floor", modes: 30, mass_source: "Floor", stiffness: "unstressed" });
    expect(massSources(m)).toEqual([
      { id: "Seismic", loads: [{ pattern: "DEAD", scale: 1 }, { pattern: "LIVE", scale: 0.25 }] },
      { id: "Floor", lateral_only: false, lump_at_stories: false, loads: [{ pattern: "DEAD", scale: 1 }] },
    ]);
    expect(modalOf(m, m.spectrum_cases![0])?.id).toBe("Modal-G");
    expect(modalOf(m, m.spectrum_cases![1])?.id).toBe("Modal");
    expect(m.version).toBe(3);
    expect(fileFormat(m)).toBe(3);
    // Through JSON (a saved file) and back: the same model.
    expect(normalizeModel(JSON.parse(JSON.stringify(m)))).toEqual(m);
  });

  it("a list that says only what the single form says is read as the single form; a file without the case set stays format 1", () => {
    const m = normalizeModel({ ...base, load_cases: base.load_cases.slice(0, 2), mass_sources: [{ id: "MS", loads: [{ pattern: "DEAD" }] }], modal_cases: [{ id: "Modal", modes: 6 }] });
    expect(m.mass_source).toEqual({ loads: [{ pattern: "DEAD", scale: 1 }] });
    expect(m.mass_sources).toBeUndefined();
    expect(m.modal).toEqual({ id: "Modal", modes: 6 });
    expect(m.modal_cases).toBeUndefined();
    expect(m.version).toBe(1);
    const old = normalizeModel({ ...base, load_cases: base.load_cases.slice(0, 2), mass_source: { loads: [{ pattern: "DEAD" }] }, modal: { id: "Modal", modes: 12 } });
    expect(JSON.stringify(old)).toBe(JSON.stringify(normalizeModel(JSON.parse(JSON.stringify(old)))));
    expect(old.version).toBe(1);
  });

  it("keeps a list of one when a modal case names its source, or a modal case has a field of its own", () => {
    const named = normalizeModel({ ...base, mass_sources: [{ id: "MS" }], modal_cases: [{ id: "Modal", modes: 6, mass_source: "MS" }] });
    expect(named.mass_sources).toEqual([{ id: "MS" }]);
    expect(named.modal_cases).toEqual([{ id: "Modal", modes: 6, mass_source: "MS" }]);
    const own = normalizeModel({ ...base, modal: { id: "Modal", modes: 6, stiffness: "unstressed" } });
    expect(own.modal).toEqual({ id: "Modal", modes: 6, stiffness: "unstressed" });
    expect(own.version).toBe(3);
    const tidy = tidyCaseSet({ ...plain(), modal: undefined, modal_cases: [{ id: "M", modes: 3 }] });
    expect(tidy.modal).toEqual({ id: "M", modes: 3 });
  });

  it("a linear case's unstressed stiffness and a spectrum case's modal case need format 3", () => {
    expect(normalizeModel({ ...base, load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }], stiffness: "unstressed" }] }).version).toBe(3);
    const m = normalizeModel({ ...base, modal: { id: "Modal", modes: 3 }, spectrum_cases: [{ id: "RSX", modal: "Modal", loads: [{ dir: "X", function: "F", scale: 1 }] }] });
    expect(m.spectrum_cases![0].modal).toBe("Modal");
    expect(m.version).toBe(3);
  });
});

describe("edits of the case set", () => {
  it("adds, renames and deletes modal cases; a rename follows into spectrum cases and the cases not to run", () => {
    let m = plain();
    m = setModalCase(m, null, { id: "Modal-U", modes: 20, stiffness: "unstressed" });
    expect(m.modal).toBeUndefined();
    expect(m.modal_cases!.map((c) => c.id)).toEqual(["Modal", "Modal-U"]);
    expect(fileFormat(m)).toBe(3);
    m = setSpectrumCase(m, null, { id: "RSX", modal: "Modal-U", loads: [{ dir: "X", function: "F", scale: 1 }] });
    m = { ...m, not_run: ["Modal-U"] };
    m = setModalCase(m, "Modal-U", { id: "MU", modes: 20, stiffness: "unstressed" });
    expect(m.spectrum_cases![0].modal).toBe("MU");
    expect(m.not_run).toEqual(["MU"]);
    refused(() => deleteModalCase(m, "MU"), "err.modalInUse");
    m = setSpectrumCase(m, "RSX", { id: "RSX", modal: "Modal", loads: [{ dir: "X", function: "F", scale: 1 }] });
    m = deleteModalCase(m, "MU");
    // Back to one modal case without a field of its own: the single form.
    expect(m.modal).toEqual({ id: "Modal", modes: 12 });
    expect(m.modal_cases).toBeUndefined();
  });

  it("refuses a modal case's wrong fields", () => {
    const m = plain();
    refused(() => setModalCase(m, null, { id: "DEAD", modes: 3 }), "err.nameExists");
    refused(() => setModalCase(m, null, { id: "M2", modes: 0 }), "err.modes");
    refused(() => setModalCase(m, null, { id: "M2", modes: 3, mass_source: "None" }), "err.unknownMassSource");
    refused(() => setModalCase(m, null, { id: "M2", modes: 3, stiffness_from: "DEAD" }), "err.modalStiffnessFrom");
    refused(() => setModalCase(m, null, { id: "M2", modes: 3, stiffness_from: "G", stiffness: "unstressed" }), "err.modalStiffness");
    refused(() => setModalCase(m, null, { id: "M2", modes: 3, type: "ritz", starts: [] }), "err.ritzStarts");
    refused(() => setSpectrumCase(m, null, { id: "RSX", modal: "None", loads: [{ dir: "X", function: "F", scale: 1 }] }), "err.unknownModal");
  });

  it("named mass sources: the default gets a name beside a second one; a rename follows into modal cases; one in use stays", () => {
    let m = plain();
    expect(namedMassSources(m).map((s) => s.id)).toEqual(["Default"]);
    m = setNamedMassSource(m, null, { id: "Floor", lateral_only: false, loads: [] });
    expect(m.mass_source).toBeUndefined();
    expect(m.mass_sources).toEqual([{ id: "Default", loads: [{ pattern: "DEAD", scale: 1 }] }, { id: "Floor", lateral_only: false }]);
    m = setModalCase(m, null, { id: "Floor modes", modes: 30, mass_source: "Floor" });
    m = setNamedMassSource(m, "Floor", { id: "Floors", lateral_only: false });
    expect(modalCases(m)[1].mass_source).toBe("Floors");
    refused(() => deleteMassSource(m, "Floors"), "err.massSourceInUse");
    refused(() => deleteMassSource(m, "Default"), "err.massSourceInUse");
    refused(() => setNamedMassSource(m, null, { id: "Floors" }), "err.nameExists");
    refused(() => setNamedMassSource(m, null, { id: "X", loads: [{ pattern: "NONE", scale: 1 }] }), "err.massPattern");
    m = deleteModalCase(m, "Floor modes");
    m = deleteMassSource(m, "Floors");
    // One source no modal case names: the single form again, without its name.
    expect(m.mass_sources).toBeUndefined();
    expect(m.mass_source).toEqual({ loads: [{ pattern: "DEAD", scale: 1 }] });
    // Format 2 for its nonlinear case G, no longer 3.
    expect(fileFormat(m)).toBe(2);
  });

  it("massSource.setDefault edits the default source and the first modal case, keeping the others", () => {
    const m = caseSet();
    const next = setMassSource(m, { loads: [{ pattern: "LIVE", scale: 1 }] }, { id: "Modal", modes: 9 });
    expect(massSources(next)[0]).toEqual({ id: "Seismic", loads: [{ pattern: "LIVE", scale: 1 }] });
    expect(massSources(next)[1]).toEqual(massSources(m)[1]);
    expect(modalCases(next)).toEqual([{ id: "Modal", modes: 9 }, ...modalCases(m).slice(1)]);
    refused(() => setMassSource(m, {}, null), "err.modalForSpectrum");
    // A model without the case set: the same model and the same field order as before.
    const old = plain();
    const same = setMassSource(old, { loads: [{ pattern: "DEAD", scale: 1 }] }, { id: "Modal", modes: 12 });
    expect(JSON.stringify(same)).toBe(JSON.stringify(old));
  });

  it("a linear case may use the unstressed stiffness; a nonlinear, cracked or named-stiffness case may not", () => {
    let m = plain();
    m = setLoadCase(m, "LIVE", { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }], stiffness: "unstressed" });
    expect(m.load_cases[1].stiffness).toBe("unstressed");
    expect(fileFormat(m)).toBe(3);
    // A form that does not know the field keeps it.
    m = setLoadCase(m, "LIVE", { id: "LIVE", loads: [{ pattern: "LIVE", scale: 2 }] });
    expect(m.load_cases[1].stiffness).toBe("unstressed");
    refused(() => setLoadCase(m, "LIVE", { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }], stiffness_from: "G" }), "err.unstressedLinear");
    refused(() => setLoadCase(m, "LIVE", { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }], nonlinear: {} }), "err.unstressedLinear");
    m = setLoadCase(m, "LIVE", { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }], stiffness: null });
    expect(m.load_cases[1].stiffness).toBeUndefined();
  });

  it("a nonlinear case named by a modal case is renamed in it and not deleted; a pattern rename follows into every source", () => {
    let m = setModalCase(plain(), null, { id: "Modal-G", modes: 5, stiffness_from: "G" });
    m = setLoadCase(m, "G", { id: "G2", loads: [{ pattern: "DEAD", scale: 1 }] });
    expect(modalCases(m)[1].stiffness_from).toBe("G2");
    refused(() => deleteLoadCase(m, "G2"), "err.caseInModal");
    m = setNamedMassSource(m, null, { id: "Floor", loads: [{ pattern: "LIVE", scale: 1 }] });
    m = upsertLoadPattern(m, "LIVE", { id: "LIVE2", type: "live" });
    expect(massSources(m)[1].loads).toEqual([{ pattern: "LIVE2", scale: 1 }]);
  });
});

describe("the named commands of the case set", () => {
  it("make the same model as the edits they call, from arguments that survive JSON", () => {
    const m = plain();
    const json = <T,>(x: T): T => JSON.parse(JSON.stringify(x));
    expect(applyCommand(m, "modalCase.set", json({ oldId: null, modalCase: { id: "M2", modes: 4, stiffness: "unstressed" as const } }))).toEqual(
      setModalCase(m, null, { id: "M2", modes: 4, stiffness: "unstressed" }),
    );
    const two = setModalCase(m, null, { id: "M2", modes: 4 });
    expect(applyCommand(two, "modalCase.delete", { id: "M2" })).toEqual(deleteModalCase(two, "M2"));
    expect(applyCommand(m, "massSource.set", json({ oldId: null, source: { id: "Floor", lateral_only: false } }))).toEqual(setNamedMassSource(m, null, { id: "Floor", lateral_only: false }));
    const withFloor = setNamedMassSource(m, null, { id: "Floor" });
    expect(applyCommand(withFloor, "massSource.delete", { id: "Floor" })).toEqual(deleteMassSource(withFloor, "Floor"));
    expect(applyCommand(m, "massSource.setDefault", json({ source: {}, modal: { id: "Modal", modes: 3 } }))).toEqual(setMassSource(m, {}, { id: "Modal", modes: 3 }));
    refused(() => applyCommand(m, "massSource.set", { oldId: null, source: { lateral_only: false } } as never), "err.commandArgs");
  });
});

describe("readers that see every modal case", () => {
  const results = (m: Model): Results => ({
    title: "",
    units: { force: "kN", length: "m" },
    notes: [],
    cases: [],
    modal: { id: firstModal(m)!.id } as Results["modal"],
    other_modal: [{ id: "Modal-G" }, { id: "Modal-floor" }] as Results["other_modal"],
  });

  it("the cases to run, the finished cases, the status and the results deleted with a modal case", () => {
    const m = caseSet();
    expect(runCaseIds(m)).toEqual(["DEAD", "LIVE", "G", "Modal", "Modal-G", "Modal-floor", "RSX", "RSY"]);
    const r = results(m);
    expect([...finishedCases(m, r)]).toEqual(["Modal", "Modal-G", "Modal-floor"]);
    expect(caseStatus(m, r, "Modal-floor").kind).not.toBe("notRun");
    expect(resultsToDelete(m, ["Modal-G"])).toEqual({ ids: new Set(["Modal-G", "RSX"]), modal: false });
    expect(resultsToDelete(m, ["Modal"])).toEqual({ ids: new Set(["Modal", "RSY"]), modal: true });
  });
});
