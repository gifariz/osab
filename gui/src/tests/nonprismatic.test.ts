// Nonprismatic sections made and edited in the app (Define > Frame Sections, shape Nonprismatic): segments
// that refer to other, ordinary sections; deleting, renaming and reshaping those sections.

import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";
import { withEnglishEditError } from "./modelText";

import { addFrame, assignFrame, deleteSection, normalizeModel, sectionReferrers, upsertSection } from "../model/ops";
import type { Model, Nonprismatic, Section } from "../model/types";

const b78 = () => JSON.parse(readFileSync(new URL("../../../tests/benchmarks/b78_nonprismatic_sections/model.json", import.meta.url), "utf8"));
const model = (): Model => normalizeModel(b78());
const np = (id: string, segments: Nonprismatic["segments"]): Section => ({ id, A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments } });
const find = (m: Model, id: string) => m.sections.find((s) => s.id === id)!;

describe("nonprismatic sections", () => {
  it("are made as the file has them, the same as a read one", () => {
    const file = b78().sections.find((s: Section) => s.id === "NP3");
    let m = model();
    m = upsertSection(m, null, np("NP3B", file.nonprismatic.segments));
    expect(find(m, "NP3B")).toEqual({ ...find(m, "NP3"), id: "NP3B" });
    expect(find(m, "NP3B").nonprismatic).toEqual(file.nonprismatic);
    // A segment with neither length is a variable one with share 1; the variations are written.
    m = upsertSection(m, null, np("NPX", [{ start: "R1", end: "R2" }]));
    expect(find(m, "NPX").nonprismatic!.segments).toEqual([{ start: "R1", end: "R2", var_length: 1, ei33: "linear", ei22: "linear" }]);
  });

  it("refer only to other, ordinary sections without I23, with lengths of 0 or more", () => {
    const m = model();
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [])))).toThrow(/at least one segment/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "NPX", end: "R1" }])))).toThrow(/Segment 1: .*itself/);
    expect(withEnglishEditError(() => upsertSection(m, "NP1", np("NP1", [{ start: "R1", end: "R2" }, { start: "R2", end: "NP1" }])))).toThrow(/Segment 2: .*itself/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "R1", end: "NP2" }])))).toThrow(/NP2 is nonprismatic itself/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "R9", end: "R1" }])))).toThrow(/unknown section R9/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "R1", end: "R2", length: -1 }])))).toThrow(/Segment 1: give a length/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "R1", end: "R2", length: 1, var_length: 1 }])))).toThrow(/Segment 1: give a length/);
    expect(withEnglishEditError(() => upsertSection(m, null, np("NPX", [{ start: "R1", end: "R2", length: 0 }, { start: "R2", end: "R2", var_length: 0 }])))).toThrow(/at least one segment a length or share greater than 0/);
    const angled = upsertSection(m, null, { id: "ANG", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-6, I23: 5e-6 }, { type: "angle", depth: 0.1, width: 0.1, flange: 0.01, web: 0.01 });
    expect(withEnglishEditError(() => upsertSection(angled, null, np("NPX", [{ start: "ANG", end: "R1" }])))).toThrow(/ANG has a product of inertia/);
  });

  it("keep their sections: no delete while referred to, renames carry through", () => {
    let m = model();
    expect(sectionReferrers(m, "R2")).toEqual(["NP1", "NP3", "NP4", "NP5", "NP6"]);
    // R3 is used by NP2 only (no frame has R3 itself).
    expect(m.frames.some((e) => e.section === "R3")).toBe(false);
    expect(withEnglishEditError(() => deleteSection(m, "R3"))).toThrow("Section R3 is a segment end of nonprismatic section(s) NP2; change or delete those first.");
    m = upsertSection(m, "R2", { ...find(m, "R2"), id: "R2X" });
    expect(sectionReferrers(m, "R2")).toEqual([]);
    expect(find(m, "NP3").nonprismatic!.segments.map((g) => [g.start, g.end])).toEqual([
      ["R1", "R2X"],
      ["R2X", "R2X"],
      ["R2X", "R1"],
    ]);
    // A nonprismatic section's own rename carries into its frames; once nothing uses R3, it goes.
    const users = m.frames.filter((e) => e.section === "NP2").map((e) => e.id);
    m = upsertSection(m, "NP2", { ...find(m, "NP2"), id: "TAPER" });
    expect(m.frames.filter((e) => e.section === "TAPER").map((e) => e.id)).toEqual(users);
    m = upsertSection(m, "TAPER", np("TAPER", [{ start: "R1", end: "R1" }]));
    expect(deleteSection(m, "R3").sections.some((s) => s.id === "R3")).toBe(false);
  });

  it("never reach a truss: not by changing the type, assigning the section or drawing", () => {
    const m = model();
    expect(withEnglishEditError(() => assignFrame(m, ["N1"], { type: "truss" }))).toThrow("Member N1 would be a truss with the nonprismatic section NP1; a truss cannot have a nonprismatic section.");
    const truss = assignFrame(m, ["N2"], { section: "R1", type: "truss" });
    expect(truss.frames.find((e) => e.id === "N2")!.type).toBe("truss");
    expect(withEnglishEditError(() => assignFrame(truss, ["N2"], { section: "NP2" }))).toThrow(/Member N2 would be a truss with the nonprismatic section NP2/);
    // A frame may take it.
    expect(assignFrame(truss, ["N2"], { section: "NP2", type: "frame" }).frames.find((e) => e.id === "N2")!.section).toBe("NP2");
    expect(withEnglishEditError(() => addFrame(m, "N1A", "N2A", { type: "truss", material: "C", section: "NP1" }))).toThrow(/A truss cannot have the nonprismatic section NP1/);
    expect(addFrame(m, "N1A", "N2A", { type: "frame", material: "C", section: "NP1" }).model.frames).toHaveLength(m.frames.length + 1);
  });

  it("a referred section cannot become nonprismatic or take I23; frames and trusses", () => {
    let m = model();
    expect(withEnglishEditError(() => upsertSection(m, "R3", np("R3", [{ start: "R1", end: "R2" }])))).toThrow(/R3 is a segment end of nonprismatic section\(s\) NP2, so it cannot become nonprismatic/);
    const withI23 = { ...find(m, "R3"), I23: 1e-5 };
    expect(withEnglishEditError(() => upsertSection(m, "R3", withI23, { type: "angle", depth: 0.16, width: 0.3, flange: 0.02, web: 0.02 }))).toThrow(/cannot take a product of inertia/);
    // An ordinary section becomes nonprismatic and loses its shape record, unless trusses use it.
    m = upsertSection(m, null, { id: "PLAIN", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3 }, { type: "rectangle", depth: 0.5, width: 0.2 });
    const n2 = m.frames.find((e) => e.id === "N2")!;
    n2.section = "PLAIN";
    n2.type = "truss";
    expect(withEnglishEditError(() => upsertSection(m, "PLAIN", np("PLAIN", [{ start: "R1", end: "R2" }])))).toThrow("Section PLAIN is used by 1 truss(es); a truss cannot have a nonprismatic section.");
    n2.type = "frame";
    m = upsertSection(m, "PLAIN", np("PLAIN", [{ start: "R1", end: "R2" }]));
    expect(find(m, "PLAIN").shape).toBeUndefined();
    expect(find(m, "PLAIN").A).toBe(0);
    // Back to ordinary: its frames lose their parts of the variation.
    m.frames.find((e) => e.id === "N2")!.nonprismatic_part = { from: 0, to: 0.5, length: 6 };
    m = upsertSection(m, "PLAIN", { id: "PLAIN", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3 }, null);
    expect(find(m, "PLAIN").nonprismatic).toBeUndefined();
    expect(m.frames.find((e) => e.id === "N2")!.nonprismatic_part).toBeUndefined();
  });
});
