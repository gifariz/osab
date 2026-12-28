import type { Component, Id, ShellView } from "../../model/types";
import { defaultViewOptions, type ViewOptions } from "../../scene/viewOptions";
import { usePrefs } from "../prefs";
import type { SliceCreator } from "../store";

export type DisplayMode = "model" | "deformed" | "forces" | "shells" | "cracked" | "reactions" | "hinges" | "lateral" | "modes" | "buckling";
/** The display modes that draw the model moved (a deformed shape, a mode or buckling shape). */
export const isDeformedMode = (mode: DisplayMode) => mode === "deformed" || mode === "modes" || mode === "buckling";
/** Which loads of the pattern shown are drawn: joint (and user wind) point loads, frame loads, area loads, or all. */
export type LoadTypes = "all" | "point" | "frame" | "area";

/**
 * Status band source for Display > Hinge States: null colours by the active case;
 * otherwise colours frame hinges, links, and fiber-wall panels by the band reached over a record set
 * (either one aggregate statistic or one record case).
 */
export type HingeBandSource =
  | { over: Id; stat: "mean" | "max" }
  | { over: Id; record: Id };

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
  /** Display > Mode Shape: the modal case (null: the first), the mode shown (1-based) and whether it moves. */
  modeCase: string | null;
  modeNumber: number;
  /** Display > Buckled Shape: the buckling case (null: the first) and its mode (1-based). */
  bucklingCase: string | null;
  bucklingMode: number;
  animate: boolean;
  /**
   * A load case's or combination's deformed shape swung as a mode shape is; off by default (a view redrawn all the
   * time after every run costs the computer and slows everything else on the page).
   */
  animateDeformed: boolean;
  /** Decimals of the load and result values shown (null: automatic, 4 significant digits). */
  decimals: number | null;
  /** Reaction components drawn (all six by default). */
  reactionComponents: string[];
  /** Colour range of shell contours (null: Auto, from the values shown). */
  contourRange: { min: number; max: number } | null;
  /** Deformed shape: areas coloured by a displacement ("none": plain). */
  deformedContour: "none" | "U" | "UX" | "UY" | "UZ";
  /** Display > Hinge States: record-set status band source (null: active case). */
  hingeBand: HingeBandSource | null;
  /** Construction stages: hide parts not present in the shown stage (default true; missing in file = true). */
  hideAbsentStages: boolean;
}

export interface DisplaySlice {
  display: Display;
  setDisplay(patch: Partial<Display>): void;
}

/** The display a new window starts with (`showValues`: off, or the user's last choice, kept with the preferences). */
export const defaultDisplay = (showValues = false): Display => ({
      mode: "model",
      caseId: null,
      component: "M3",
      scale: 1,
      showValues,
      tensionSide: true,
      loadsPattern: null,
      loadTypes: "all",
      options: defaultViewOptions(),
      shellComponent: "M11",
      averaged: false,
      crackedDir: "m11",
      crackedShow: "factors",
      crackedOf: "floors",
      modeCase: null,
      modeNumber: 1,
      bucklingCase: null,
      bucklingMode: 1,
      animate: true,
      animateDeformed: false,
      reactionComponents: ["FX", "FY", "FZ", "MX", "MY", "MZ"],
      contourRange: null,
      deformedContour: "none",
      decimals: null,
      hingeBand: null,
      hideAbsentStages: true,
});

export const createDisplaySlice: SliceCreator<DisplaySlice> = (set, get) => ({
    display: defaultDisplay(usePrefs.getState().showValues),

    setDisplay(patch) {
      const now = get().display;
      // A colour range is in the view's own values (displacements, shell forces, a shape's numbers): a new view starts on Auto.
      const fresh = patch.mode !== undefined && patch.mode !== now.mode && !("contourRange" in patch) ? { contourRange: null } : {};
      set({ display: { ...now, ...patch, ...fresh } });
    },
});
