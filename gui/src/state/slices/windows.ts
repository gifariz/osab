import type { Id } from "../../model/types";
import type { SliceCreator } from "../store";

export type DialogName =
  | "new"
  | "materials"
  | "sections"
  | "patterns"
  | "cases"
  | "combos"
  | "restraints"
  | "springs"
  | "jointLoads"
  | "frameLoads"
  | "frameAssign"
  | "frameModifiers"
  | "frameReleases"
  | "frameOffsets"
  | "frameInsertion"
  | "areaInsertion"
  | "diaphragms"
  | "assignDiaphragm"
  | "jointMasses"
  | "massSource"
  | "pDelta"
  | "cracking"
  | "spectrumFunctions"
  | "areaModifiers"
  | "areaSections"
  | "areaAssign"
  | "areaLoads"
  | "divideFrames"
  | "divideAreas"
  | "mergeFloorAreas"
  | "jointCoords"
  | "grid"
  | "storyData"
  | "tables"
  | "about"
  | "examples"
  | "importReport"
  | "exportText"
  | "exportReport"
  | "welcome"
  | "check"
  | "preferences"
  | "analysisOptions"
  | "runCases"
  | "groups"
  | "pierLabels"
  | "spandrelLabels"
  | "meshSettings"
  | "angleLimits"
  | "beamTorsion"
  | "areaMesh"
  | "areaCracking"
  | "frameCracking"
  | "frameOutputStations"
  | "loadSets"
  | "assignLoadSet"
  | "objectProps"
  | "snapOptions"
  | "floorMeshing"
  | "specialJoint"
  | "lineSpringProps"
  | "linkProps"
  | "toolbars"
  | "areaSpringProps"
  | "lineSprings"
  | "areaSprings"
  | "move"
  | "replicate"
  | "selectType"
  | "showLoads"
  | "displayOptions";

export interface Notice {
  text: string;
  level: "info" | "error";
  /** Stays until clicked, with a Copy button (errors of the app's own code, to report). */
  sticky?: boolean;
}

export interface WindowsSlice {
  /** Open windows, the one used last at the end. */
  windows: { name: DialogName; item: Id | null; seq: number }[];
  dialog: DialogName | null;
  notice: Notice | null;
  /** Member shown in the member diagram panel. */
  memberPanel: Id | null;
  /** Left panel tab: the model explorer tree or the properties of the current tool/selection. */
  leftTab: "model" | "properties" | "results";
  /** Item a Define dialog opens on (e.g. the material double-clicked in the explorer). */
  dialogItem: Id | null;
  /** Opens a window (or brings it to the front with this item); null closes the window used last. */
  openDialog(d: DialogName | null, item?: Id | null): void;
  /** Closes one window. */
  closeDialog(d: DialogName): void;
  /** Brings a window to the front. */
  focusDialog(d: DialogName): void;
  setLeftTab(tab: "model" | "properties" | "results"): void;
  notify(text: string, level?: Notice["level"], sticky?: boolean): void;
  setMemberPanel(id: Id | null): void;
}

export const createWindowsSlice: SliceCreator<WindowsSlice> = (set, get) => ({
    dialog: null,
    windows: [],
    notice: null,
    memberPanel: null,
    leftTab: "model",
    dialogItem: null,

    openDialog(dialog, item = null) {
      // Define > Story Data and Edit > Edit Grid are one window.
      const name = dialog === "storyData" ? "grid" : dialog;
      const rest = get().windows.filter((w) => w.name !== name);
      // `seq`: the order the windows were opened in (their order in the page; the front one is the last in the list).
      const seq = get().windows.find((w) => w.name === name)?.seq ?? Math.max(0, ...get().windows.map((w) => w.seq)) + 1;
      const windows = name === null ? get().windows.slice(0, -1) : [...rest, { name, item, seq }];
      const top = windows[windows.length - 1];
      set({ windows, dialog: top?.name ?? null, dialogItem: top?.item ?? null, pick: null });
    },

    closeDialog(name) {
      const windows = get().windows.filter((w) => w.name !== name && !(name === "storyData" && w.name === "grid"));
      const top = windows[windows.length - 1];
      set({ windows, dialog: top?.name ?? null, dialogItem: top?.item ?? null, pick: null });
    },

    focusDialog(name) {
      const w = get().windows.find((x) => x.name === name);
      if (!w) return;
      const windows = [...get().windows.filter((x) => x.name !== name), w];
      set({ windows, dialog: w.name, dialogItem: w.item });
    },

    setLeftTab(leftTab) {
      set({ leftTab });
    },

    notify(text, level = "info", sticky = false) {
      set({ notice: { text, level, ...(sticky ? { sticky } : {}) } });
    },

    setMemberPanel(memberPanel) {
      set({ memberPanel });
    },
});
