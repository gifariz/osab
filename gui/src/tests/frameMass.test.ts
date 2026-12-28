// A mass source's `frame_mass` (a split frame's mass at its pieces' ends): read from the single source and from
// each named one, kept by the edits only when it is "pieces" (the default is left out), and the dialog's text in
// both languages.

import { describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import { cleanMassSource, normalizeModel, setMassSource, setNamedMassSource } from "../model/ops";

describe("frame mass at the pieces' ends", () => {
  it("is read from the single mass source and from each named one", () => {
    const one = normalizeModel({ mass_source: { frame_mass: "pieces", lump_at_stories: false } });
    expect(one.mass_source).toEqual({ lump_at_stories: false, frame_mass: "pieces" });
    const three = normalizeModel({
      version: 3,
      mass_sources: [{ id: "A", frame_mass: "pieces" }, { id: "B" }, { id: "C", frame_mass: "object" }],
    });
    expect(three.mass_sources).toEqual([{ id: "A", frame_mass: "pieces" }, { id: "B" }, { id: "C" }]);
  });

  it("is kept only when it is pieces", () => {
    expect(cleanMassSource({ frame_mass: "pieces" })).toEqual({ frame_mass: "pieces" });
    expect(cleanMassSource({})).toBeUndefined();
  });

  it("is written by the default source's edit and by a named source's edit", () => {
    let m = normalizeModel({});
    m = setMassSource(m, { elements: true, frame_mass: "pieces", loads: [] }, null);
    expect(m.mass_source).toEqual({ frame_mass: "pieces" });
    m = setMassSource(m, { elements: true, loads: [] }, null);
    expect(m.mass_source).toBeUndefined();
    let n = normalizeModel({ version: 3, mass_sources: [{ id: "A" }, { id: "B" }] });
    n = setNamedMassSource(n, "B", { id: "B", frame_mass: "pieces", loads: [] });
    expect(n.mass_sources?.[1]).toEqual({ id: "B", frame_mass: "pieces" });
    expect(n.mass_sources?.[0]).toEqual({ id: "A" });
  });

  it("has its dialog text in both languages", () => {
    setLang("id");
    const id = t("mass.framePieces");
    setLang("en");
    expect(t("mass.framePieces")).toMatch(/joint/);
    expect(id).not.toBe(t("mass.framePieces"));
  });
});
