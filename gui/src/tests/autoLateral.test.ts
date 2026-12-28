import { describe, expect, it } from "vitest";
import { savedFile } from "../model/test/savedFile";
import { withEnglishEditError } from "./modelText";
import { deleteObjects, normalizeModel, setAsce716, setWindLoads, upsertLoadPattern } from "../model/ops";
import { renameObjects } from "../model/relabel";
import { autoKindOf } from "../ui/dialogs/AutoLateralForms";
import type { Asce716Seismic, Model } from "../model/types";

const seismic: Asce716Seismic = { dir: "X", period: "user", t: 1, ss: 1, s1: 0.4, tl: 8, site: "D", r: 8, ie: 1 };

function model(): Model {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 0, y: 0, z: 3 }],
    stories: [{ id: "Base", z: 0 }, { id: "Story1", z: 3 }],
    diaphragms: [{ id: "D1" }],
    load_patterns: [
      { id: "EX", type: "seismic", auto: "asce7-16", seismic },
      { id: "EU", type: "seismic", auto: "user-seismic", wind_loads: [{ story: "Story1", diaphragm: "D1", fx: 10, x: 0, y: 0, set: 2, ecc_ratio: 0.05 }] },
      { id: "WX", type: "wind", auto: "asce7-16", wind: { angle: 0, speed: 115, all_cases: true } },
      { id: "DEAD", type: "dead", self_weight: 1 },
    ],
  });
}

describe("automatic lateral loads", () => {
  it("a file's ASCE 7-16 and user seismic patterns are read and kept", () => {
    const m = model();
    const p = (id: string) => m.load_patterns.find((x) => x.id === id)!;
    expect(p("EX")).toMatchObject({ auto: "asce7-16", seismic });
    expect(p("EU")).toMatchObject({ auto: "user-seismic", wind_loads: [{ fx: 10, set: 2, ecc_ratio: 0.05 }] });
    expect(p("WX")).toMatchObject({ auto: "asce7-16", wind: { angle: 0, speed: 115, all_cases: true } });
  });

  it("ASCE 7-16 settings are set, removed and checked", () => {
    let m = setAsce716(model(), "EX", { ...seismic, directions: [{ dir: "X" }, { dir: "Y", eccentricity: -1 }], dir: undefined });
    expect(m.load_patterns[0].seismic?.directions).toHaveLength(2);
    m = setAsce716(m, "EX", null);
    expect(m.load_patterns[0]).not.toHaveProperty("auto");
    expect(m.load_patterns[0]).not.toHaveProperty("seismic");
    expect(withEnglishEditError(() => setAsce716(model(), "DEAD", seismic))).toThrow(/Wind or Seismic/);
    expect(withEnglishEditError(() => setAsce716(model(), "EX", { ...seismic, period: "user", t: undefined }))).toThrow(/period T/);
    expect(() => setAsce716(model(), "EX", { ...seismic, top_story: "Nope" })).toThrow();
    expect(withEnglishEditError(() => setAsce716(model(), "WX", { angle: 0, speed: 0 }))).toThrow(/wind speed/);
  });

  it("user loads on a Seismic pattern keep their set and eccentricity ratio; changing the type drops the automatic loads", () => {
    let m = setWindLoads(model(), "EU", [{ story: "Story1", diaphragm: "D1", fy: 5, x: 0, y: 0, set: 3, ecc_ratio: 0.1 }]);
    expect(m.load_patterns[1]).toMatchObject({ auto: "user-seismic", wind_loads: [{ fy: 5, set: 3, ecc_ratio: 0.1 }] });
    m = upsertLoadPattern(m, "EX", { id: "EX", type: "wind" });
    expect(m.load_patterns[0]).not.toHaveProperty("seismic");
    expect(m.load_patterns[0]).not.toHaveProperty("auto");
    m = upsertLoadPattern(m, "WX", { id: "WX", type: "wind" });
    expect(m.load_patterns[2]).toHaveProperty("wind");
  });

  it("values that a run refuses are refused when they are entered", () => {
    const user = (ecc_ratio: number) => () => setWindLoads(model(), "EU", [{ story: "Story1", diaphragm: "D1", fy: 5, x: 0, y: 0, ecc_ratio }]);
    expect(user(0.1)).not.toThrow();
    expect(withEnglishEditError(user(-0.1))).toThrow(/Eccentricity ratios/);
    const widths = (width: number, depth: number) => () =>
      setAsce716(model(), "WX", { angle: 0, speed: 115, widths: [{ story: "Story1", diaphragm: "D1", width, depth, x: 0, y: 0 }] });
    expect(widths(12, 0)).not.toThrow();
    expect(withEnglishEditError(widths(-12, 5))).toThrow(/Story1 and diaphragm D1: the exposure width/);
    expect(withEnglishEditError(widths(12, -5))).toThrow(/Story1 and diaphragm D1: the exposure width/);
    const site = (fa: number, fv: number) => () => setAsce716(model(), "EX", { ...seismic, site: undefined, fa, fv });
    expect(site(1.2, 1.5)).not.toThrow();
    for (const [fa, fv] of [[0, 1.5], [-1, 1.5], [1.2, 0], [1.2, -1.5]]) expect(withEnglishEditError(site(fa, fv))).toThrow(/Fa and Fv above 0/);
    const range = { top_story: "Base", bottom_story: "Story1" };
    expect(() => setAsce716(model(), "EX", { ...seismic, top_story: "Story1", bottom_story: "Base" })).not.toThrow();
    expect(withEnglishEditError(() => setAsce716(model(), "EX", { ...seismic, ...range }))).toThrow(/top story must be above/);
    expect(withEnglishEditError(() => setAsce716(model(), "EX", { ...seismic, top_story: "Base" }))).toThrow(/top story must be above/);
    expect(withEnglishEditError(() => setAsce716(model(), "WX", { angle: 0, speed: 115, ...range }))).toThrow(/top story must be above/);
  });

  // One pattern of every kind the model format has (docs/MODEL_FORMAT.md, load_patterns[].auto).
  const spectrum = { dir: "X", period: "user", t: 1, sds: 1, sd1: 0.6, s1: 0.5, tl: 8, r: 8, ie: 1, method: 1, spectrum: [[0, 0.4], [0.4, 1], [6, 0.08]] };
  const kds = { directions: [{ dir: "Y", eccentricity: -1 }], period: "approximate", zone: "I", site: "S4", deep_stiff_site: true, tl: 5, r: 6, ie: 1 };
  const areaWind = { angle: 0, speed: 115, exposure_from: "areas", area_cp: [{ area: "W1", cp: 0.8 }, { area: "W2", cp: -0.5, face: "leeward" }] };
  const wind22 = { angle: 90, case: 3, speed: 120, cp_windward: 0.8, cp_leeward: -0.5, cp_windward_second: 0.7, cp_leeward_second: -0.4 };
  const windKds = {
    angle: 0, speed: 30, exposure: "A", kd: 0.85, kzt: 1.1, importance: 1.05, parapet: 1, flexible: true, high_rise: true,
    across: true, torsion: true, damping_across: 0.02, scale_across: 0.4, gd: 2.5, beta: 1, height: 40, width: 5, depth: 12,
  };
  function everyKind() {
    return {
      units: { force: "kN", length: "m" },
      nodes: [{ id: "1", x: 0, y: 0, z: 0 }, { id: "2", x: 4, y: 0, z: 0 }, { id: "3", x: 4, y: 0, z: 3 }, { id: "4", x: 0, y: 0, z: 3 }],
      areas: [{ id: "W1", nodes: ["1", "2", "3", "4"] }, { id: "W2", nodes: ["4", "3", "2", "1"] }],
      stories: [{ id: "Base", z: 0 }, { id: "Story1", z: 3 }],
      diaphragms: [{ id: "D1" }],
      load_patterns: [
        { id: "WU", type: "wind", auto: "user-wind", wind_loads: [{ story: "Story1", diaphragm: "D1", fx: 10, x: 0, y: 0 }] },
        { id: "EU", type: "seismic", auto: "user-seismic", wind_loads: [{ story: "Story1", diaphragm: "D1", fy: 5, x: 0, y: 0 }] },
        { id: "E16", type: "seismic", auto: "asce7-16", seismic },
        { id: "W16", type: "wind", auto: "asce7-16", wind: areaWind },
        { id: "E22", type: "seismic", auto: "asce7-22", seismic_spectrum: spectrum },
        { id: "W22", type: "wind", auto: "asce7-22", wind: wind22 },
        { id: "EK", type: "seismic", auto: "kds41-17-00", seismic_spectrum: kds },
        { id: "WK", type: "wind", auto: "kds41-12-00", wind: windKds },
      ],
    };
  }
  const pat = (m: Model, id: string) => m.load_patterns.find((x) => x.id === id)!;

  it("every kind of automatic lateral loads goes through opening and saving unchanged", () => {
    const raw = everyKind();
    const m = normalizeModel(structuredClone(raw));
    for (const p of raw.load_patterns) {
      const { id, type, ...auto } = p;
      expect(pat(m, id)).toMatchObject({ id, type, ...auto });
    }
    // Saved and opened again: the same model.
    expect(normalizeModel(savedFile(m))).toEqual(m);
    // An unknown kind is dropped.
    expect(normalizeModel({ ...raw, load_patterns: [{ id: "X", type: "seismic", auto: "nbc-2099" }] }).load_patterns[0]).not.toHaveProperty("auto");
  });

  it("editing a pattern of the newer codes keeps its kind and settings while its type stays", () => {
    let m = normalizeModel(everyKind());
    for (const id of ["E22", "W22", "EK", "WK"]) m = upsertLoadPattern(m, id, { id, type: pat(m, id).type });
    expect(pat(m, "E22")).toMatchObject({ auto: "asce7-22", seismic_spectrum: spectrum });
    expect(pat(m, "W22")).toMatchObject({ auto: "asce7-22", wind: wind22 });
    expect(pat(m, "EK")).toMatchObject({ auto: "kds41-17-00", seismic_spectrum: kds });
    expect(pat(m, "WK")).toMatchObject({ auto: "kds41-12-00", wind: windKds });
    // Another type drops them; so does removing the automatic loads.
    const other = upsertLoadPattern(m, "EK", { id: "EK", type: "wind" });
    expect(pat(other, "EK")).not.toHaveProperty("auto");
    expect(pat(other, "EK")).not.toHaveProperty("seismic_spectrum");
    expect(pat(setAsce716(m, "E22", null), "E22")).not.toHaveProperty("seismic_spectrum");
    // The Automatic Lateral Loads form shows each kind as its own, not as user loads.
    expect(["WU", "EU", "E16", "E22", "W22", "EK", "WK", "DEAD"].map((id) => (pat(m, id) ? autoKindOf(pat(m, id)) : "none"))).toEqual(["user", "user", "asce7-16", "asce7-22", "asce7-22", "kds41-17-00", "kds41-12-00", "none"]);
    // Code settings of another kind do not keep a pattern: seismic_spectrum on an ASCE 7-16 pattern goes.
    const odd = normalizeModel({ ...everyKind(), load_patterns: [{ id: "E", type: "seismic", auto: "asce7-16", seismic_spectrum: spectrum }] });
    expect(pat(upsertLoadPattern(odd, "E", { id: "E", type: "seismic" }), "E")).not.toHaveProperty("auto");
  });

  it("renaming an area carries its name into the wind pressure coefficients by area", () => {
    const m = normalizeModel(everyKind());
    const r = renameObjects(m, { nodes: new Map(), frames: new Map(), links: new Map(), areas: new Map([["W1", "A7"]]) });
    expect(pat(r, "W16").wind?.area_cp).toEqual([{ area: "A7", cp: 0.8 }, { area: "W2", cp: -0.5, face: "leeward" }]);
    expect(pat(m, "W16").wind?.area_cp?.[0].area).toBe("W1");
  });

  it("deleting an area takes its wind pressure coefficient with it", () => {
    const m = normalizeModel(everyKind());
    expect(pat(deleteObjects(m, [], [], [], ["W1"]), "W16").wind?.area_cp).toEqual([{ area: "W2", cp: -0.5, face: "leeward" }]);
    // A joint deleted takes its areas, and their coefficients.
    expect(pat(deleteObjects(m, ["1"], []), "W16").wind?.area_cp).toEqual([]);
  });
});
