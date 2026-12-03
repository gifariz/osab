import type { Component, Id, ShellView } from "../../model/types";
import { defaultViewOptions, type ViewOptions } from "../../scene/viewOptions";
import type { SliceCreator } from "../store";

export type DisplayMode = "model" | "deformed" | "forces" | "shells" | "cracked" | "reactions" | "lateral" | "modes";
/** Which loads of the pattern shown are drawn: joint (and user wind) point loads, frame loads, area loads, or all. */
export type LoadTypes = "all" | "point" | "frame" | "area";

export interface Display {
  mode: DisplayMode;
  /** Load case shown in results views. */
  caseId: Id | null;
  component: Component;
  /** Multiplies the automatic scale of deformed shapes and diagrams. */
  scale: number;
  showValues: boolean;
  /** Draw moment diagrams on the tension side (the default). */
  tensionSide: boolean;
  /** Load case whose loads are drawn on the model (null = none). */
  loadsPattern: Id | null;
  /** Which of its loads are drawn. */
  loadTypes: LoadTypes;
  /** View > Set Display Options (Ctrl+W): texts, symbols, object types and effects (saved in the model file). */
  options: ViewOptions;
  /** Shell force shown as contours (Display > Shell Forces). */
  shellComponent: ShellView;
  /** Contours averaged at joints (smooth) or per element corner (not averaged). */
  averaged: boolean;
  /** Cracked factors shown: of local direction 1 (m11) or 2 (m22). */
  crackedDir: "m11" | "m22";
  /** The cracked view shows the factors, or the designed floor bars at the bottom or top (direction from crackedDir). */
  crackedShow: "factors" | "bottom" | "top";
  /** Designed bars shown of the floors or the beams (when both have them). */
  crackedOf: "floors" | "beams";
  /** Display > Mode Shape: the mode shown (1-based) and whether it moves. */
  modeNumber: number;
  animate: boolean;
  /** Decimals of the load and result values shown (null: automatic, 4 significant digits). */
  decimals: number | null;
  /** Reaction components drawn (all six by default). */
  reactionComponents: string[];
  /** Colour range of shell contours (null: Auto, from the values shown). */
  contourRange: { min: number; max: number } | null;
  /** Deformed shape: areas coloured by a displacement ("none": plain). */
  deformedContour: "none" | "U" | "UX" | "UY" | "UZ";
}

export interface DisplaySlice {
  display: Display;
  setDisplay(patch: Partial<Display>): void;
}

export const createDisplaySlice: SliceCreator<DisplaySlice> = (set, get) => ({
    display: {
      mode: "model",
      caseId: null,
      component: "M3",
      scale: 1,
      showValues: true,
      tensionSide: true,
      loadsPattern: null,
      loadTypes: "all",
      options: defaultViewOptions(),
      shellComponent: "M11",
      averaged: false,
      crackedDir: "m11",
      crackedShow: "factors",
      crackedOf: "floors",
      modeNumber: 1,
      animate: true,
      reactionComponents: ["FX", "FY", "FZ", "MX", "MY", "MZ"],
    contourRange: null,
    deformedContour: "none",
    decimals: null,
    },

    setDisplay(patch) {
      set({ display: { ...get().display, ...patch } });
    },
});
