// Analyze > Other Options: the comparison rules as one choice. The file keeps
// each rule's own key; this reads them together and sets or clears them all at once, so a model whose keys were
// set apart (or with the chord over the flexible length) opens unchanged and shows as mixed.

import { massSources } from "../caseSet";
import type { MassSource, Model } from "../types";
import { setDrillingStiffness, setEdgeTies, setInsertionOffsets, setWallPoisson } from "./settings";
import { setGeometricStiffness } from "./supports";
import { clone } from "./shared";

/**
 * The rules, in the order the window lists them: the frames' geometric stiffness from the chord joint to joint,
 * insertion offsets moving the drawing only, no drilling stiffness, no edge constraints, walls without Poisson
 * coupling, and every mass source with the frame mass at the pieces' ends. `chordOnly` (the chord over the flexible
 * length) and `framePiecesSome` (only some mass sources with the frame mass at the pieces) are not among them: a file
 * may have them, and they show the box as mixed.
 */
export const COMPARISON_RULES = ["chordJoints", "drawingOnly", "noDrilling", "noEdgeTies", "noWallPoisson", "framePieces"] as const;
export type ComparisonRule = (typeof COMPARISON_RULES)[number] | "chordOnly" | "framePiecesSome";

/** Every mass source of the model, the default one included when none is given. */
function sources(m: Model): MassSource[] {
  const list = massSources(m);
  return list.length ? list : [{}];
}

/** The rules the model has on, in the window's order (`chordOnly` and `framePiecesSome` in their rules' places). */
export function comparisonRulesOn(m: Model): ComparisonRule[] {
  const g = m.p_delta?.geometric_stiffness;
  const on: (ComparisonRule | false)[] = [
    g === "chord-joint-to-joint" ? "chordJoints" : g === "chord-only" ? "chordOnly" : false,
    m.insertion_offsets === "drawing-only" && "drawingOnly",
    m.drilling_stiffness === "off" && "noDrilling",
    m.edge_ties === "off" && "noEdgeTies",
    m.wall_poisson === "off" && "noWallPoisson",
    sources(m).every((s) => s.frame_mass === "pieces") ? "framePieces" : sources(m).some((s) => s.frame_mass === "pieces") && "framePiecesSome",
  ];
  return on.filter((r): r is ComparisonRule => r !== false);
}

/** The box: every rule on, none, or mixed (some on, or the chord over the flexible length). */
export function comparisonState(m: Model): "on" | "off" | "mixed" {
  const on = comparisonRulesOn(m);
  if (on.length === 0) return "off";
  return COMPARISON_RULES.every((r) => on.includes(r)) ? "on" : "mixed";
}

/** Sets every comparison rule (`on`) or clears every one, each through its own key. */
export function setComparisonRules(m: Model, on: boolean): Model {
  let out = setGeometricStiffness(m, on ? "chord-joint-to-joint" : "consistent");
  out = setInsertionOffsets(out, on);
  out = setDrillingStiffness(out, !on);
  out = setEdgeTies(out, !on);
  out = setWallPoisson(out, !on);
  // The frame mass in every mass source, each source and the list kept as they are otherwise (no source given:
  // the default one, written only to have the frame mass at the pieces).
  const frameMass = (src: MassSource): MassSource => {
    const next = { ...src };
    if (on) next.frame_mass = "pieces";
    else delete next.frame_mass;
    return next;
  };
  out = clone(out);
  if (out.mass_sources?.length) out.mass_sources = out.mass_sources.map(frameMass);
  else if (out.mass_source) {
    const single = frameMass(out.mass_source);
    if (Object.keys(single).length) out.mass_source = single;
    else delete out.mass_source;
  } else if (on) out.mass_source = { frame_mass: "pieces" };
  return out;
}
