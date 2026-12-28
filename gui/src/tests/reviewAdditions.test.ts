// 19 Dec review additions:
// (a) hingeLibraryCache surfaces backend errors instead of silently returning an empty library.
// (b) Direct history iterations.stall and line_search.tolerance accept number | "off",
//     and nonlinear static default events is Off on models with fiber walls (old or library form,
//     excluding capacity-only entries) and On otherwise.
// (d) normalizeModel round-trips hinge_rules, area_sections[].hinges, areas[].hinges, and
//     capacity-only entries (including omitted frame hinge `at`).
//     (Live `osab mesh` parity check lives in `gui/e2e/hinge-library.spec.ts`.)
// Also verifies Indonesian labels for all new strings.

import { afterEach, describe, expect, it, vi } from "vitest";

import { setLang, t } from "../i18n";
import { backend } from "../ipc/backend";
import { fetchGeneratedHinges } from "../ipc/hingeLibraryCache";
import { normalizeModel, withFileFormat } from "../model/io/normalize";
import { EditError, newModel, setHistoryCase } from "../model/ops";
import type { Model } from "../model/types";
import { hasFiberWalls, initialNonlinearEvents } from "../ui/dialogs/LoadPatternDialogs";
import { objectProps } from "../ui/properties/rows";

/** Library-form model with a rule on a section, a listed definition on an area, and a capacity-only entry. */
function libraryFormWallModel(): Model {
  const m = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3] });
  m.stories = [{ id: "S1", z: 3 }];
  m.materials = [
    { id: "C30", type: "concrete", E: 25e6, nu: 0.2, weight: 24, fc: 30_000 },
    { id: "S500", type: "steel", E: 200e6, nu: 0.3, weight: 78.5, fy: 500_000 },
  ];
  m.sections = [
    { id: "B300", A: 0.15, I22: 0.001125, I33: 0.003125, J: 0.002, width: 0.3, depth: 0.5 },
  ];
  m.area_sections = [
    {
      id: "W250",
      type: "shell-thin",
      thickness: 0.25,
      material: "C30",
      property_type: "wall",
      hinges: [{ property: "FW_RULE" }],
    },
    {
      id: "W300",
      type: "shell-thin",
      thickness: 0.3,
      material: "C30",
      property_type: "wall",
    },
  ];
  m.hinge_rules = [
    {
      id: "FW_RULE",
      type: "fiber-wall",
      thickness: { from: "section" },
      concrete: { from: "section" },
      steel: "S500",
      vertical: 0.005,
    },
  ];
  m.hinge_properties = [
    {
      id: "FW_LISTED",
      type: "fiber-wall",
      thickness: 0.3,
      concrete: "C30",
      steel: "S500",
      vertical: 0.004,
    },
    {
      id: "V2_CAP_P1",
      type: "single",
      direction: "V2",
      behaviour: "capacity",
      over: "pier",
      capacity: 600,
    },
    {
      id: "V2_CAP_BEAM",
      type: "single",
      direction: "V2",
      behaviour: "capacity",
      capacity: 250,
    },
  ];
  m.nodes = [
    { id: "N1", x: 0, y: 0, z: 0 },
    { id: "N2", x: 2, y: 0, z: 0 },
    { id: "N3", x: 0, y: 0, z: 3 },
    { id: "N4", x: 2, y: 0, z: 3 },
    { id: "N5", x: 0, y: 3, z: 0 },
    { id: "N6", x: 2, y: 3, z: 0 },
    { id: "N7", x: 0, y: 3, z: 3 },
    { id: "N8", x: 2, y: 3, z: 3 },
  ];
  m.supports = [
    { node: "N1", fix: "fixed" },
    { node: "N2", fix: "fixed" },
    { node: "N5", fix: "fixed" },
    { node: "N6", fix: "fixed" },
  ];
  m.frames = [
    {
      id: "F1",
      type: "frame",
      nodes: ["N3", "N7"],
      section: "B300",
      material: "C30",
      hinges: [{ property: "V2_CAP_BEAM" }],
    },
  ];
  m.areas = [
    {
      id: "A1",
      nodes: ["N1", "N2", "N4", "N3"],
      section: "W250",
      pier: "P1",
      hinges: [{ property: "V2_CAP_P1" }],
    },
    {
      id: "A2",
      nodes: ["N5", "N6", "N8", "N7"],
      section: "W300",
      pier: "P2",
      hinges: [{ property: "FW_LISTED" }],
    },
  ];
  return m;
}

afterEach(() => {
  vi.restoreAllMocks();
  setLang("en");
});

describe("19 Dec addition (a): hingeLibraryCache error surfacing", () => {
  it("returns loadError instead of swallowing backend.generatedHinges failures", async () => {
    const m = libraryFormWallModel();
    vi.spyOn(backend, "generatedHinges").mockRejectedValueOnce(new Error("wasm bridge failed"));
    const reply = await fetchGeneratedHinges(m);
    expect(reply.generated).toEqual([]);
    expect(reply.errors).toEqual([]);
    expect(reply.loadError).toBe("wasm bridge failed");

    // Area properties show the error message when loadError is present.
    const groups = objectProps(m, "area", "A1", ["A1"], reply);
    const assign = groups.find((g) => g.key === "assignments");
    const hingeRow = assign?.rows.find((r) => r.label === t("df.hpTitle"));
    expect(hingeRow).toBeDefined();
    expect(hingeRow!.value).toContain("wasm bridge failed");
    expect(hingeRow!.title).toContain("wasm bridge failed");
  });
});

describe("19 Dec addition (b): solver defaults (stall 'off' & nonlinear static events)", () => {
  it("accepts iterations.stall = 'off' and preserves it on round-trip, while refusing line_search.tolerance = 'off'", () => {
    const m = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3] });
    m.load_patterns = [{ id: "DEAD", type: "dead", self_weight: 0, node_loads: [], frame_loads: [], area_loads: [] }];
    m.time_functions = [{ id: "TF1", points: [[0, 0], [1, 1]] }];

    const updated = setHistoryCase(m, null, {
      id: "TH1",
      type: "direct",
      nonlinear: true,
      factor: "kept",
      steps: { count: 10, dt: 0.01 },
      loads: [{ pattern: "DEAD", function: "TF1", scale: 1 }],
      iterations: { newton: 10, stall: "off" },
      line_search: { tolerance: 0.1, trials: 4 },
    });

    const hc = updated.history_cases?.find((c) => c.id === "TH1");
    expect(hc?.iterations?.stall).toBe("off");
    expect(hc?.line_search?.tolerance).toBe(0.1);

    // Round-trip through JSON + normalizeModel preserves written stall: "off"
    const rt = normalizeModel(JSON.parse(JSON.stringify(withFileFormat(updated))));
    const rtHc = rt.history_cases?.find((c) => c.id === "TH1");
    expect(rtHc?.iterations?.stall).toBe("off");
    expect(rtHc?.line_search?.tolerance).toBe(0.1);

    // Rejects arbitrary strings and line_search.tolerance = "off"
    expect(() =>
      setHistoryCase(m, null, {
        id: "TH_BAD_STALL",
        type: "direct",
        nonlinear: true,
        steps: { count: 10, dt: 0.01 },
        loads: [{ pattern: "DEAD", function: "TF1", scale: 1 }],
        iterations: { stall: "none" as unknown as "off" },
      }),
    ).toThrow(EditError);
    expect(() =>
      setHistoryCase(m, null, {
        id: "TH_LS_OFF",
        type: "direct",
        nonlinear: true,
        steps: { count: 10, dt: 0.01 },
        loads: [{ pattern: "DEAD", function: "TF1", scale: 1 }],
        line_search: { tolerance: "off" as unknown as number },
      }),
    ).toThrow(EditError);
  });

  it("detects fiber walls (legacy and library form) while excluding capacity-only entries", () => {
    // Plain model: no fiber walls -> events default is On ("" for new case)
    const plain = newModel({ xSpacings: [3], ySpacings: [3], storyHeights: [3] });
    expect(hasFiberWalls(plain)).toBe(false);
    expect(initialNonlinearEvents(plain)).toBe("");

    // Legacy wall_reinforcement on section used by an area -> fiber wall (unused section does not count)
    const legacyUnusedSec: Model = {
      ...plain,
      area_sections: [
        {
          id: "W1",
          type: "shell-thin",
          thickness: 0.25,
          material: "C30",
          wall_reinforcement: { steel: "S500", vertical: 0.005 },
        },
      ],
    };
    expect(hasFiberWalls(legacyUnusedSec)).toBe(false);
    const legacySec: Model = {
      ...legacyUnusedSec,
      areas: [{ id: "A1", nodes: ["N1", "N2", "N3", "N4"], section: "W1" }],
    };
    expect(hasFiberWalls(legacySec)).toBe(true);
    expect(initialNonlinearEvents(legacySec)).toBe("off");

    // Library-form fiber-wall rule on section -> fiber wall
    const libRule = libraryFormWallModel();
    expect(hasFiberWalls(libRule)).toBe(true);
    expect(initialNonlinearEvents(libRule)).toBe("off");

    // Capacity-only V2 entry on area (no fiber-wall) -> NOT a fiber wall
    const capOnly: Model = {
      ...plain,
      area_sections: [{ id: "W1", type: "shell-thin", thickness: 0.25, material: "C30" }],
      hinge_properties: [{ id: "V2_CAP", type: "single", direction: "V2", behaviour: "capacity", over: "pier", capacity: 500 }],
      areas: [{ id: "A1", nodes: ["N1", "N2", "N3", "N4"], section: "W1", pier: "P1", hinges: [{ property: "V2_CAP" }] }],
    };
    expect(hasFiberWalls(capOnly)).toBe(false);
    expect(initialNonlinearEvents(capOnly)).toBe("");

    // Existing nonlinear static case with omitted events keeps "" (shows Default Off/On per hasFiberWalls)
    expect(
      initialNonlinearEvents(libRule, { id: "GRAV", loads: [], nonlinear: {} }),
    ).toBe("");
    expect(
      initialNonlinearEvents(libRule, { id: "GRAV", loads: [], nonlinear: { events: "on" } }),
    ).toBe("on");
  });
});

describe("19 Dec addition (d): normalizeModel round-trip of library-form hinges", () => {
  it("preserves hinge_rules, area_sections[].hinges, areas[].hinges, and capacity-only entries", () => {
    const orig = libraryFormWallModel();
    const origJson = JSON.stringify(withFileFormat(orig), null, 2);
    const rtModel = normalizeModel(JSON.parse(origJson));

    // Structural preservation checks
    expect(rtModel.hinge_rules).toHaveLength(1);
    expect(rtModel.hinge_rules![0].id).toBe("FW_RULE");
    expect(rtModel.area_sections.find((s) => s.id === "W250")?.hinges).toEqual([{ property: "FW_RULE" }]);
    expect(rtModel.areas.find((a) => a.id === "A1")?.hinges).toEqual([{ property: "V2_CAP_P1" }]);
    expect(rtModel.areas.find((a) => a.id === "A2")?.hinges).toEqual([{ property: "FW_LISTED" }]);
    expect(rtModel.hinge_properties?.map((p) => p.id)).toEqual(["FW_LISTED", "V2_CAP_P1", "V2_CAP_BEAM"]);
    // Omitted `at` on capacity-only frame hinge remains omitted
    const f1Hinge = rtModel.frames.find((f) => f.id === "F1")?.hinges?.[0];
    expect(f1Hinge).toEqual({ property: "V2_CAP_BEAM" });
    expect("at" in (f1Hinge ?? {})).toBe(false);
  });
});

describe("19 Dec additions: Indonesian labels", () => {
  it("provides Indonesian translations for all new review-addition labels", () => {
    setLang("id");
    expect(t("df.hlLoadError", { msg: "gagal" })).toContain("gagal");
    expect(t("df.hlLoadError", { msg: "gagal" })).not.toContain("Could not load");
    expect(t("hc.off")).toBe("Nonaktif");
    expect(t("hc.iterStallOff")).toContain("Macet");
    expect(t("hc.factorKept")).toContain("matriks baru");
    expect(t("lc.eventsDefaultOff")).toContain("Nonaktif");
    expect(t("lc.eventsDefaultOn")).toContain("Aktif");
  });
});
