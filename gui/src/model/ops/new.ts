import type { UnitSystem } from "../../units/units";
import { deckDepth, newDeck } from "../deck";
import { makeGrid } from "../grid";
import { MODEL_FORMAT } from "../io/normalize";
import { rectangle } from "../sections";
import type { Grid, Model } from "../types";
import { newDiaphragms } from "./settings";

export interface NewModelOptions {
  xSpacings: number[];
  ySpacings: number[];
  storyHeights: number[];
  title?: string;
  /** Display units of the new model (missing = SI); the model itself is always in kN, m. */
  units?: UnitSystem;
  /** The default materials' region (missing = United States). */
  region?: MaterialRegion;
}

/** Default materials: United States (Fy 345 MPa steel, 4000 psi concrete) or metric (S355 steel, C30/37 concrete). */
export type MaterialRegion = "us" | "metric";

/**
 * An empty 3D model with a grid, steel and concrete, a frame section, a slab and a wall section and the
 * load patterns Dead and Live with their cases, ready to draw. (Plane-frame analysis is an option set later: see `setPlaneFrame`.)
 */
export function newModel(o: NewModelOptions): Model {
  const grid: Grid = makeGrid(o.xSpacings, o.ySpacings, o.storyHeights);
  return {
    version: MODEL_FORMAT,
    title: o.title ?? "",
    dimension: "3D",
    units: { force: "kN", length: "m" },
    materials:
      o.region === "metric"
        ? [
            // S355 steel (E 210 GPa, Fy 355 MPa, Fu 490 MPa) and C30/37 concrete (Ecm 33 GPa, fck 30 MPa), 78.5 and 25 kN/m^3.
            { id: "Steel", type: "steel", E: 210e6, nu: 0.3, weight: 78.5, fy: 355e3, fu: 490e3 },
            { id: "Concrete", type: "concrete", E: 33e6, nu: 0.2, weight: 25, fc: 30e3 },
          ]
        : [
            // Default unit weights (490 and 150 lb/ft^3) in kN/m^3.
            // Strengths: Fy 345 MPa, Fu 450 MPa (a common structural steel); f'c 28 MPa (4000 psi).
            { id: "Steel", type: "steel", E: 200e6, nu: 0.3, weight: 76.9729, fy: 345e3, fu: 450e3 },
            { id: "Concrete", type: "concrete", E: 25e6, nu: 0.2, weight: 23.5631, fc: 28e3 },
          ],
    // A 300 x 300 mm square, so members can be drawn straight away.
    sections: [{ id: "FSEC1", ...rectangle(0.3, 0.3), depth: 0.3, width: 0.3 }],
    // Slab1 and Wall1, so areas can be drawn straight away.
    area_sections: [
      { id: "Slab1", type: "shell-thin", material: "Concrete", thickness: 0.2, property_type: "slab" },
      { id: "Deck1", type: "membrane", material: "Concrete", thickness: deckDepth(newDeck("Steel")), property_type: "deck", one_way: true, deck: newDeck("Steel") },
      { id: "Wall1", type: "shell-thin", material: "Concrete", thickness: 0.2, property_type: "wall" },
    ],
    areas: [],
    nodes: [],
    frames: [],
    supports: [],
    // Patterns Dead (self-weight multiplier 1) and Live, each with its own case.
    load_patterns: [
      { id: "Dead", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] },
      { id: "Live", type: "live", node_loads: [], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "Dead", loads: [{ pattern: "Dead", scale: 1 }] },
      { id: "Live", loads: [{ pattern: "Live", scale: 1 }] },
    ],
    load_combinations: [],
    springs: [],
    links: [],
    // Modal case (Eigen, 12 modes) with its default mass source.
    modal: { id: "Modal", modes: 12 },
    diaphragms: newDiaphragms(),
    gui: { grid, sectionShapes: { FSEC1: { shape: "rectangle", depth: 0.3, width: 0.3 } }, ...(o.units && o.units !== "SI" ? { units: o.units } : {}) },
  };
}
