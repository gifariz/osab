import { describe, expect, it } from "vitest";

import { CASE_SET_FORMAT, CRACKING_FORMAT, FIRST_FORMAT, MEMORY_FORMAT, MODEL_FORMAT, NONLINEAR_FORMAT, fileFormat, normalizeModel, withFileFormat } from "./normalize";
import { checkFile, savedFile } from "../test/savedFile";

// The nonlinear fields of file format 2 (docs/MODEL_FORMAT.md): the app has no forms for them yet, but opening and
// saving a model keeps them as the file gives them, and a model is written as format 2 only when it uses one.

const linear = {
  materials: [{ id: "S", E: 200e6, nu: 0.3 }],
  sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
  nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", z: -1 }],
  frames: [{ id: "C", type: "frame", nodes: ["1", "2"], material: "S", section: "R", line_spring: "SL" }],
  supports: [{ node: "3", fix: "fixed" }],
  links: [{ id: "L", type: "linear", nodes: ["3", "1"], property: "G1" }],
  link_properties: [{ id: "G1", fixed: ["U2", "U3", "R1", "R2", "R3"], stiffness: { U1: 4000 } }],
  springs: [{ node: "2", ux: 500 }],
  line_spring_props: [{ id: "SL", u2: 1000 }],
  area_spring_props: [{ id: "SOIL", u3: 20000 }],
  load_patterns: [{ id: "DEAD", type: "dead", node_loads: [{ node: "2", fz: -10 }] }],
  load_cases: [{ id: "LIN", loads: [{ pattern: "DEAD", scale: 1 }] }],
};

const nonlinear = {
  ...linear,
  version: 2,
  link_properties: [{ ...linear.link_properties[0], nonlinear: { U1: { law: "gap", stiffness: 120000, opening: 0.01 } } }],
  springs: [{ node: "2", ux: 500, one_sided: { ux: "compression" } }],
  line_spring_props: [{ id: "SL", u2: 1000, one_sided: { u2: "compression" } }],
  area_spring_props: [{ id: "SOIL", u3: 20000, one_sided: { u3: "tension" } }],
  load_cases: [
    ...linear.load_cases,
    { id: "NL0", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
    { id: "NL1", loads: [{ pattern: "DEAD", scale: 0.5 }], nonlinear: { continue_from: "NL0" } },
    { id: "W", loads: [{ pattern: "DEAD", scale: 1 }], stiffness_from: "NL1" },
  ],
};

describe("the nonlinear fields (file format 2)", () => {
  it("are kept when a model is opened and saved", () => {
    checkFile(nonlinear, "format 2 file");
    const m = savedFile(normalizeModel(nonlinear), "saved");
    expect(m.version).toBe(2);
    expect(m.link_properties?.[0].nonlinear).toEqual({ U1: { law: "gap", stiffness: 120000, opening: 0.01 } });
    expect(m.springs[0].one_sided).toEqual({ ux: "compression" });
    expect(m.line_spring_props?.[0].one_sided).toEqual({ u2: "compression" });
    expect(m.area_spring_props?.[0].one_sided).toEqual({ u3: "tension" });
    expect(m.load_cases.map((c) => [c.id, c.nonlinear, c.stiffness_from])).toEqual([
      ["LIN", undefined, undefined],
      ["NL0", {}, undefined],
      ["NL1", { continue_from: "NL0" }, undefined],
      ["W", undefined, "NL1"],
    ]);
    // Opened again: the same model.
    expect(savedFile(normalizeModel(m))).toEqual(m);
  });

  it("make the file format 2; a model without them stays format 1", () => {
    expect([FIRST_FORMAT, NONLINEAR_FORMAT, CASE_SET_FORMAT, CRACKING_FORMAT, MEMORY_FORMAT, MODEL_FORMAT]).toEqual([1, 2, 3, 4, 5, 5]);
    const plain = savedFile(normalizeModel(linear));
    expect(plain.version).toBe(1);
    expect(JSON.stringify(plain)).not.toMatch(/"(nonlinear|one_sided|stiffness_from|continue_from)"/);
    // Each field alone needs format 2.
    const variants = [
      { ...linear, link_properties: nonlinear.link_properties },
      { ...linear, springs: nonlinear.springs },
      { ...linear, line_spring_props: nonlinear.line_spring_props },
      { ...linear, area_spring_props: nonlinear.area_spring_props },
      { ...linear, load_cases: nonlinear.load_cases.slice(0, 2) },
    ];
    for (const v of variants) expect(normalizeModel(v).version).toBe(2);
    // The version is worked out again when the model is written: a model that no longer uses them is format 1.
    const m = normalizeModel(nonlinear);
    const without = { ...m, load_cases: m.load_cases.slice(0, 1), link_properties: [], springs: [], line_spring_props: [], area_spring_props: [] };
    expect(fileFormat(without)).toBe(1);
    expect(withFileFormat(without).version).toBe(1);
    expect(withFileFormat(m)).toBe(m);
  });

  it("are converted from a file in other units", () => {
    const inNmm = { ...nonlinear, units: { force: "N", length: "mm" } };
    const m = normalizeModel(inNmm);
    // Stiffness N/mm -> kN/m (x 1), opening mm -> m.
    expect((m.link_properties?.[0].nonlinear?.U1 as { stiffness: number } | undefined)?.stiffness).toBeCloseTo(120000, 6);
    expect((m.link_properties?.[0].nonlinear?.U1 as { opening?: number } | undefined)?.opening).toBeCloseTo(1e-5, 12);
  });

  it("keep a case's geometry (P-Delta) as the file gives it", () => {
    const withPDelta = {
      ...nonlinear,
      load_cases: [...linear.load_cases, { id: "NLP", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: { geometry: "p-delta" } }],
    };
    checkFile(withPDelta, "format 2 file with P-Delta");
    const m = savedFile(normalizeModel(withPDelta), "saved");
    expect(m.load_cases[1].nonlinear).toEqual({ geometry: "p-delta" });
    expect(savedFile(normalizeModel(m))).toEqual(m);
    // A case with only its geometry is a nonlinear case: format 2.
    expect(normalizeModel({ ...linear, load_cases: withPDelta.load_cases }).version).toBe(2);
    // Another value is not a geometry the file format knows.
    const bad = { ...withPDelta, load_cases: [{ ...withPDelta.load_cases[1], nonlinear: { geometry: "other" } }] };
    expect(() => checkFile(bad)).toThrow();
  });

  it("are refused by the schema in a newer format", () => {
    expect(() => checkFile({ ...nonlinear, version: MODEL_FORMAT + 1 })).toThrow();
  });
});

describe("format 5 fields", () => {
  const matNl = {
    points: [[-0.003, -30000], [-0.002, -30000], [0, 0], [0.0001, 2000]],
    from: { curve: "mander", fc: 30000, strain_at_fc: 0.002 },
    hysteresis: "concrete" as const,
    energy_factor: 0.5,
    limits: { IO: { compression: 0.002 }, CP: { compression: 0.005, tension: 0.01 } },
  };
  const wallReinf = { vertical: 0.005, concrete: "C", steel: "R", fibers: { concrete: 7, steel: 6 }, bars_out_of_concrete: true };
  const hingeProp = {
    id: "H1",
    type: "moment-rotation" as const,
    direction: "M3" as const,
    relative: { moment: false, rotation: false },
    points: [[0, 20], [0.02, 30], [0.04, 12], [0.1, 10]],
    beyond_last: "extrapolate" as const,
    hysteresis: "kinematic" as const,
    limits: { IO: 0.01, LS: 0.02, CP: 0.03 },
  };
  const plasticLaw = {
    law: "plastic" as const,
    hysteresis: "pivot" as const,
    pivot: { alpha1: 2, alpha2: 2, beta1: 0.5, beta2: 0.5, eta: 0 },
    points: [[-0.02, -120], [-0.01, -100], [0, 0], [0.01, 100], [0.02, 120]],
    limits: { IO: 0.008, LS: 0.015 },
  };

  it("are kept losslessly on open and save and raise the file format to 5", () => {
    const full = {
      ...linear,
      version: 5,
      wall_element: "simplified" as const,
      slab_element: "simplified" as const,
      materials: [
        { id: "C", type: "concrete" as const, E: 25e6, nu: 0.2, nonlinear: matNl },
        { id: "R", type: "steel" as const, E: 200e6, nu: 0.3 },
      ],
      hinge_properties: [hingeProp],
      frames: [{ ...linear.frames[0], material: "C", hinges: [{ property: "H1", at: 0.05 }] }],
      links: [{ ...linear.links[0], direction: [1, 0, 0] as [number, number, number] }],
      link_properties: [{ id: "G1", stiffness: { U1: 10000, R3: 16000 }, nonlinear: { R3: plasticLaw } }],
      area_sections: [{ id: "W1", type: "shell-thin" as const, material: "C", thickness: 0.3, property_type: "wall" as const, wall_reinforcement: wallReinf }],
      areas: [{ id: "A1", nodes: ["1", "2", "3"], section: "W1", wall_reinforcement: { vertical: 0.008 } }],
      monitors: [
        { id: "M_WALL", wall: "A1", measure: "fiber.concrete_compression" as const },
        { id: "M_HINGE", frame: "C", hinge: 0, measure: "plastic.R3" as const },
      ],
      load_cases: [
        ...linear.load_cases,
        { id: "PUSH", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: { events: "event-to-event", max_steps: 200 } },
      ],
      time_functions: [{ id: "TF1", dt: 0.01, values: [0, 1, 0] }],
      history_cases: [
        {
          id: "DH1",
          type: "direct" as const,
          nonlinear: true,
          continue_from: "PUSH",
          geometry: "p-delta" as const,
          integration: { method: "hht", alpha: -0.1 },
          steps: { count: 10, dt: 0.01 },
          substeps: { max: 0.01, min: 0.001 },
          tolerance: 1e-5,
          damping: { rayleigh: { mass: 0.2, stiffness: 0.002 } },
          loads: [{ dir: "X" as const, function: "TF1", scale: 1 }],
        },
      ],
    };
    checkFile(full, "format 5 file");
    const saved = savedFile(normalizeModel(full), "format 5 saved");
    expect(saved.version).toBe(5);
    expect(saved.wall_element).toBe("simplified");
    expect(saved.slab_element).toBe("simplified");
    expect(saved.materials[0].nonlinear).toEqual(matNl);
    expect(saved.hinge_properties).toEqual([hingeProp]);
    expect(saved.frames[0].hinges).toEqual([{ property: "H1", at: 0.05 }]);
    expect(saved.links[0].direction).toEqual([1, 0, 0]);
    expect(saved.link_properties?.[0].nonlinear).toEqual({ R3: plasticLaw });
    expect(saved.area_sections[0].wall_reinforcement).toEqual(wallReinf);
    expect(saved.areas[0].wall_reinforcement).toEqual({ vertical: 0.008 });
    expect(saved.monitors).toEqual(full.monitors);
    expect(saved.load_cases[1].nonlinear).toEqual({ events: "event-to-event", max_steps: 200 });
    expect(saved.history_cases).toEqual(full.history_cases);
    expect(savedFile(normalizeModel(saved))).toEqual(saved);
  });

  it("each format-5 field alone raises the version to 5", () => {
    const variants: Record<string, unknown>[] = [
      { ...linear, materials: [{ ...linear.materials[0], nonlinear: matNl }] },
      { ...linear, area_sections: [{ id: "W1", type: "shell-thin", material: "S", thickness: 0.3, property_type: "wall", wall_reinforcement: wallReinf }] },
      { ...linear, area_sections: [{ id: "W1", type: "shell-thin", material: "S", thickness: 0.3, property_type: "wall" }], areas: [{ id: "A1", nodes: ["1", "2", "3"], section: "W1", wall_reinforcement: { vertical: 0.005 } }] },
      { ...linear, wall_element: "simplified" },
      { ...linear, slab_element: "simplified" },
      { ...linear, link_properties: [{ id: "G1", nonlinear: { U1: plasticLaw } }] },
      { ...linear, link_properties: [{ id: "G1", nonlinear: { U2: { law: "multilinear", points: [[-1, -1], [0, 0], [1, 1]] } } }] },
      { ...linear, hinge_properties: [hingeProp] },
      { ...linear, frames: [{ ...linear.frames[0], hinges: [{ property: "H1", at: 0.1 }] }] },
      { ...linear, monitors: [{ id: "M1", wall: "A1", measure: "fiber.concrete_compression" }] },
      { ...linear, monitors: [{ id: "M2", frame: "C", hinge: 0, measure: "deformation.R3" }] },
      { ...linear, load_cases: [{ ...linear.load_cases[0], nonlinear: { events: "event-to-event" } }] },
      { ...linear, load_cases: [{ ...linear.load_cases[0], nonlinear: { max_steps: 50 } }] },
      { ...linear, history_cases: [{ id: "DH", type: "direct", steps: { count: 10, dt: 0.01 }, loads: [] }] },
    ];
    for (const v of variants) expect(normalizeModel(v).version).toBe(5);
    // "shell" is the default and does not raise the format.
    expect(normalizeModel({ ...linear, wall_element: "shell", slab_element: "shell" }).version).toBe(1);
  });

  it("carries limit_states, plastic link limits, and acceptance without loss and without raising the format", () => {
    const limit_states = [{ id: "IO" }, { id: "LS" }, { id: "CP" }];
    const acceptance = {
      checks: [
        { id: "drift-mean", quantity: "story_drift" as const, limit: 0.02, over: "MCE-mean", statistic: "mean" as const },
        { id: "links-CP", quantity: "components" as const, limit_state: "CP", over: "MCE-mean", statistic: "mean" as const },
      ],
    };
    const withAcceptance = {
      ...linear,
      version: 5,
      limit_states,
      link_properties: [{ id: "G1", stiffness: { U1: 10000, R3: 16000 }, nonlinear: { R3: plasticLaw } }],
      acceptance,
    };
    checkFile(withAcceptance, "format 5 file with limit_states and acceptance");
    const saved = savedFile(normalizeModel(withAcceptance), "saved with limit_states and acceptance");
    expect(saved.version).toBe(5);
    expect(saved.limit_states).toEqual(limit_states);
    expect(saved.link_properties?.[0].nonlinear).toEqual({ R3: plasticLaw });
    expect(saved.acceptance).toEqual(acceptance);
    expect(savedFile(normalizeModel(saved))).toEqual(saved);

    // limit_states and acceptance alone change no file format version.
    const plainWithAcc = savedFile(normalizeModel({ ...linear, limit_states, acceptance }));
    expect(plainWithAcc.version).toBe(1);
    expect(plainWithAcc.limit_states).toEqual(limit_states);
    expect(plainWithAcc.acceptance).toEqual(acceptance);
  });
});
