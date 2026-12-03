import { describe, expect, it } from "vitest";
import { savedFile } from "./test/savedFile";

import { firstOfType, guessMaterialType } from "./materials";
import { EditError, deleteMaterial, newModel, normalizeModel, upsertMaterial } from "./ops";

const fresh = () => newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });

describe("material types", () => {
  it("new models have a steel and a concrete material with their strengths", () => {
    const m = fresh();
    expect(m.materials.map((x) => [x.id, x.type, x.fy, x.fu, x.fc])).toEqual([
      ["Steel", "steel", 345e3, 450e3, undefined],
      ["Concrete", "concrete", undefined, undefined, 28e3],
    ]);
    expect(firstOfType(m, "steel")).toBe("Steel");
    expect(firstOfType(m, "other")).toBeUndefined();
  });

  it("files without types get one from E; each type keeps only its own strengths", () => {
    expect(guessMaterialType(200e6)).toBe("steel");
    expect(guessMaterialType(25e6)).toBe("concrete");
    expect(guessMaterialType(70e3)).toBe("other");
    const m = normalizeModel({
      materials: [
        { id: "S", E: 2e8, nu: 0.3 },
        { id: "C", E: 2.5e7, nu: 0.2, fy: 400e3, fc: 30e3 },
        { id: "T", type: "other", E: 1e6, nu: 0.3, fy: 1 },
      ],
    });
    expect(m.materials.map((x) => [x.id, x.type, x.fy, x.fc])).toEqual([
      ["S", "steel", undefined, undefined],
      ["C", "concrete", undefined, 30e3],
      ["T", "other", undefined, undefined],
    ]);
    expect(normalizeModel(savedFile(m)).materials).toEqual(m.materials);
  });

  it("saving drops the strengths of other types and refuses strengths of 0 or less", () => {
    const m = upsertMaterial(fresh(), "Steel", { id: "Steel", type: "other", E: 200e6, nu: 0.3, fy: 345e3 });
    expect(m.materials[0]).toEqual({ id: "Steel", type: "other", E: 200e6, nu: 0.3 });
    expect(() => upsertMaterial(fresh(), "Steel", { id: "Steel", type: "steel", E: 200e6, nu: 0.3, fy: 0 })).toThrow(EditError);
  });

  it("orthotropic materials keep their moduli; E, G and nu left out are e1, g12 and u12", () => {
    const o = { E: [20e6, 5e6, 8e6], nu: [0.15, 0.1, 0.12], G: [3e6, 4e6, 1.5e6] };
    const m = normalizeModel({ materials: [{ id: "W", type: "other", orthotropic: o }] });
    expect(m.materials[0]).toEqual({ id: "W", type: "other", E: 20e6, G: 3e6, nu: 0.15, orthotropic: o });
    expect(normalizeModel(savedFile(m)).materials).toEqual(m.materials);
    // Editing E, G or nu edits e1, g12 or u12; the other moduli stay.
    const base = { ...fresh(), materials: m.materials };
    const e = upsertMaterial(base, "W", { id: "W", type: "other", E: 21e6, G: 3.5e6 });
    expect(e.materials[0].orthotropic).toEqual({ E: [21e6, 5e6, 8e6], nu: [0.15, 0.1, 0.12], G: [3.5e6, 4e6, 1.5e6] });
    // A file in N and mm: the moduli are stresses.
    const mm = normalizeModel({ units: { force: "N", length: "mm" }, materials: [{ id: "W", type: "other", orthotropic: { E: [2e4, 5e3, 8e3], nu: [0.15, 0.1, 0.12], G: [3e3, 4e3, 1.5e3] } }] });
    expect(mm.materials[0].orthotropic?.E[0]).toBeCloseTo(20e6, 3);
    expect(mm.materials[0].orthotropic?.G[2]).toBeCloseTo(1.5e6, 3);
    expect(mm.materials[0].orthotropic?.nu).toEqual([0.15, 0.1, 0.12]);
  });

  it("a deck's steel follows a rename and counts as a use", () => {
    const m = upsertMaterial(fresh(), "Steel", { id: "S355", type: "steel", E: 200e6, nu: 0.3 });
    expect(m.area_sections.find((s) => s.id === "Deck1")?.deck?.steel).toBe("S355");
    expect(() => deleteMaterial(m, "S355")).toThrow(EditError);
  });
});
