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
  | "frameHinges"
  | "frameOffsets"
  | "frameInsertion"
  | "areaInsertion"
  | "diaphragms"
  | "assignDiaphragm"
  | "jointMasses"
  | "massSources"
  | "monitors"
  | "pushoverCurve"
  | "histories"
  | "exportAnimation"
  | "frameDiagram"
  | "pDelta"
  | "cracking"
  | "spectrumFunctions"
  | "timeFunctions"
  | "groundMotions"
  | "recordSets"
  | "acceptance"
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
  | "download"
  | "check"
  | "preferences"
  | "analysisOptions"
  | "runCases"
  | "groups"
  | "pierLabels"
  | "spandrelLabels"
  | "meshSettings"
  | "angleLimits"
  | "otherOptions"
  | "areaMesh"
  | "objectCracking"
  | "frameOutputStations"
  | "loadSets"
  | "assignLoadSet"
  | "objectProps"
  | "snapOptions"
  | "floorMeshing"
  | "specialJoint"
  | "lineSpringProps"
  | "linkProps"
  | "hingeProps"
  | "areaHinges"
  | "hingeInspect"
  | "toolbars"
  | "areaSpringProps"
  | "lineSprings"
  | "areaSprings"
  | "move"
  | "replicate"
  | "selectType"
  | "showLoads"
  | "displayOptions"
  | "analysisMessages"
  | "runLog";

export interface Notice {
  text: string;
  level: "info" | "error";
  /** Stays until clicked, with a Copy button (errors of the app's own code, to report). */
  sticky?: boolean;
  /** Stays until clicked, with the button for the Windows app (web version: a model above the browser's limit). */
  download?: boolean;
}

export interface WindowsSlice {
  /** Open windows, the one used last at the end. */
  windows: { name: DialogName; item: Id | null; seq: number }[];
  /**
   * Whether the front window is the active part of the app. A click outside the windows (the view, the side panel,
   * the menus) makes them inactive: still shown, but Esc and keys go to the view; a click in a window activates it.
   */
  windowActive: boolean;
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
  /** The windows stay shown but are no longer active (a click outside them). */
  deactivateWindows(): void;
  setLeftTab(tab: "model" | "properties" | "results"): void;
  notify(text: string, level?: Notice["level"], sticky?: boolean, download?: boolean): void;
  setMemberPanel(id: Id | null): void;
}

export const createWindowsSlice: SliceCreator<WindowsSlice> = (set, get) => ({
    dialog: null,
    windows: [],
    windowActive: false,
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
      set({ windows, dialog: top?.name ?? null, dialogItem: top?.item ?? null, pick: null, windowActive: !!top });
    },

    closeDialog(name) {
      const windows = get().windows.filter((w) => w.name !== name && !(name === "storyData" && w.name === "grid"));
      const top = windows[windows.length - 1];
      // The window behind becomes the active one when the active one closes.
      set({ windows, dialog: top?.name ?? null, dialogItem: top?.item ?? null, pick: null, windowActive: get().windowActive && !!top });
    },

    focusDialog(name) {
      const w = get().windows.find((x) => x.name === name);
      if (!w) return;
      const windows = [...get().windows.filter((x) => x.name !== name), w];
      set({ windows, dialog: w.name, dialogItem: w.item, windowActive: true });
    },

    deactivateWindows() {
      if (get().windowActive) set({ windowActive: false });
    },

    setLeftTab(leftTab) {
      set({ leftTab });
    },

    notify(text, level = "info", sticky = false, download = false) {
      set({ notice: { text, level, ...(sticky ? { sticky } : {}), ...(download ? { download } : {}) } });
    },

    setMemberPanel(memberPanel) {
      set({ memberPanel });
    },
});
