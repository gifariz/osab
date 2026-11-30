// Every menu/toolbar command in one place, with its shortcut and when it is available.

import { planLevels } from "../model/grid";
import { usePrefs } from "../state/prefs";
import { deleteSelection, importFile, openFile, runAnalysis, saveFile, selectAllInView, storeSelectedMeshes } from "../actions";
import { mergeFrames } from "../model/frameMerge";
import { removeStoredMeshes } from "../model/storedMesh";
import { backend } from "../ipc/backend";
import { t, type Key } from "../i18n";
import { gridOf } from "../model/ops";
import { isDemo } from "../demo";
import { selectionCount, useStore, type DialogName, type DisplayMode, type ViewKind } from "../state/store";
import { allOn, setAll, type ViewOptions } from "../scene/viewOptions";
import { zoomToFit } from "./ViewportPanel";

export interface Command {
  shortcut?: string;
  run(): void;
  enabled?(): boolean;
  checked?(): boolean;
}

const s = () => useStore.getState();
const dialog = (d: DialogName) => () => s().openDialog(d);
const hasSelection = () => selectionCount(s().selection) > 0;
const hasNodes = () => s().selection.nodes.length > 0;
const hasFrames = () => s().selection.frames.length > 0;
const hasAreas = () => s().selection.areas.length > 0;
const hasResults = () => s().results !== null;
const opts = () => s().display.options;
const setOpts = (options: ViewOptions) => s().setDisplay({ options });
const extruded = () => opts().extrudeFrames && opts().extrudeAreas;
const display = (mode: DisplayMode) => () => {
  if (mode !== "model" && !s().results) {
    s().notify(t("msg.runFirst"));
    return;
  }
  s().setDisplay({ mode });
  if (mode !== "forces") s().setMemberPanel(null);
};

/**
 * Undeformed Shape (F4): back to the model with the default display: no loads, labels, extrusion,
 * local axes or analysis mesh. The view, zoom, selection, hidden objects and results stay.
 */
function defaultView() {
  const o = setAll(setAll(opts(), "labels", false), "localAxes", false);
  s().setDisplay({ mode: "model", loadsPattern: null, options: { ...o, extrudeFrames: false, extrudeAreas: false, mesh: false } });
  s().setMemberPanel(null);
}

/**
 * Edit > Merge Frames: silent (no window, no message); the frames it makes and the selected frames left as they
 * were are selected.
 */
function mergeSelectedFrames() {
  let ids: string[] = [];
  let merged = 0;
  s().edit((m) => {
    const r = mergeFrames(m, s().selection.frames);
    ids = r.ids;
    merged = r.merged;
    return r.model;
  });
  if (merged) s().select(ids.map((id) => ({ kind: "frame" as const, id })), "replace");
}

/** The elevation direction shown last (the toolbar's elevation button opens it again). */
let lastElev: ViewKind = "elev-xz";

export function setViewKind(kind: ViewKind) {
  const st = s();
  if (kind === "elev-xz" || kind === "elev-yz") lastElev = kind;
  const g = gridOf(st.model);
  const keep = st.view.kind === kind;
  // Without grid lines that way: through the joint nearest the model's middle.
  const middle = (k: "x" | "y") => {
    const ns = st.model.nodes;
    if (!ns.length) return 0;
    const c = (Math.min(...ns.map((n) => n[k])) + Math.max(...ns.map((n) => n[k]))) / 2;
    return ns.reduce((b, n) => (Math.abs(n[k] - c) < Math.abs(b - c) ? n[k] : b), ns[0][k]);
  };
  const at =
    kind === "plan"
      ? keep ? st.view.at : g.stories[g.stories.length - 1]?.z ?? 0
      : kind === "elev-xz"
        ? keep ? st.view.at : g.y[0]?.coord ?? middle("y")
        : kind === "elev-yz"
          ? keep ? st.view.at : g.x[0]?.coord ?? middle("x")
          : 0;
  st.setView({ kind, at });
}

/** Moves a plan or elevation view to the next story / grid line (dir = +1 or -1). */
export function stepView(dir: 1 | -1) {
  const st = s();
  const g = gridOf(st.model);
  const list =
    st.view.kind === "plan" ? planLevels(g).map((x) => x.z) : st.view.kind === "elev-xz" ? g.y.map((x) => x.coord) : st.view.kind === "elev-yz" ? g.x.map((x) => x.coord) : [];
  if (!list.length) return;
  let i = list.findIndex((v) => Math.abs(v - st.view.at) < 1e-6);
  i = Math.max(0, Math.min(list.length - 1, (i < 0 ? 0 : i) + dir));
  st.setView({ kind: st.view.kind, at: list[i] });
}

/** How much one zoom step (View > Zoom In / Out One Step) enlarges or shrinks the view. */
const ZOOM_STEP = 1.25;
const zoomStep = (factor: number) => window.dispatchEvent(new CustomEvent("osab-zoom", { detail: factor }));

export const commands = {
  newModel: { shortcut: "Ctrl+N", run: dialog("new") },
  open: { shortcut: "Ctrl+O", run: () => void openFile() },
  openExample: { run: dialog("examples") },
  import: { run: () => void importFile() },
  export: { run: dialog("exportText") },
  save: { shortcut: "Ctrl+S", run: () => void saveFile(false) },
  saveAs: { shortcut: "Ctrl+Shift+S", run: () => void saveFile(true) },

  undo: { shortcut: "Ctrl+Z", run: () => s().undo(), enabled: () => s().past.length > 0 },
  redo: { shortcut: "Ctrl+Y", run: () => s().redo(), enabled: () => s().future.length > 0 },
  del: { shortcut: "Del", run: deleteSelection, enabled: hasSelection },
  move: { shortcut: "Ctrl+M", run: dialog("move"), enabled: hasSelection },
  replicate: { shortcut: "Ctrl+R", run: dialog("replicate"), enabled: hasSelection },
  selectAll: { shortcut: "Ctrl+A", run: selectAllInView },
  clearSelection: { shortcut: "Esc", run: () => s().clearSelection(), enabled: hasSelection },
  divideFrames: { run: dialog("divideFrames"), enabled: hasFrames },
  mergeFrames: { run: mergeSelectedFrames, enabled: () => s().selection.frames.length > 1 },
  divideAreas: { run: dialog("divideAreas"), enabled: hasAreas },
  mergeFloorAreas: { run: dialog("mergeFloorAreas"), enabled: () => s().selection.areas.length > 1 },
  storeMesh: { run: () => void storeSelectedMeshes(), enabled: hasAreas },
  removeStoredMesh: {
    run: () => s().edit((m) => removeStoredMeshes(m, s().selection.areas)),
    enabled: () => s().selection.areas.some((id) => s().model.areas.find((a) => a.id === id)?.user_mesh),
  },
  editGrid: { run: dialog("grid") },
  jointCoords: { run: dialog("jointCoords") },

  view3d: { shortcut: "Ctrl+Shift+F3", run: () => setViewKind("3d"), checked: () => s().view.kind === "3d" },
  // The 3D view in parallel projection (no perspective), kept with the model's view options.
  parallel: { run: () => setOpts({ ...opts(), parallel: !opts().parallel }), checked: () => opts().parallel },
  viewPlan: { shortcut: "Ctrl+Shift+F1", run: () => setViewKind("plan"), checked: () => s().view.kind === "plan" },
  viewXZ: { shortcut: "Ctrl+Shift+F2", run: () => setViewKind("elev-xz"), checked: () => s().view.kind === "elev-xz" },
  viewYZ: { run: () => setViewKind("elev-yz"), checked: () => s().view.kind === "elev-yz" },
  // The toolbar's one elevation button: the elevation direction shown last (X-Z at first); its list picks the line.
  viewElev: {
    run: () => setViewKind(s().view.kind === "elev-yz" || (s().view.kind !== "elev-xz" && lastElev === "elev-yz") ? "elev-yz" : "elev-xz"),
    checked: () => s().view.kind === "elev-xz" || s().view.kind === "elev-yz",
  },
  viewUp: { shortcut: "PgUp", run: () => stepView(1), enabled: () => s().view.kind !== "3d" },
  viewDown: { shortcut: "PgDn", run: () => stepView(-1), enabled: () => s().view.kind !== "3d" },
  fit: { shortcut: "F3", run: zoomToFit },
  addView: { run: () => s().addView(), enabled: () => s().views.length < 4 },
  snapOptions: { run: dialog("snapOptions") },
  closeView: { run: () => s().closeView(s().activeView), enabled: () => s().views.length > 1 },
  viewTabs: { run: () => s().setViewLayout(s().viewLayout === "tabs" ? "side" : "tabs"), checked: () => s().viewLayout === "tabs", enabled: () => s().views.length > 1 },
  zoomIn: { shortcut: "Shift+F2", run: () => zoomStep(ZOOM_STEP) },
  zoomOut: { shortcut: "Shift+F3", run: () => zoomStep(1 / ZOOM_STEP) },
  hideSelection: { run: () => s().hide(s().selection), enabled: hasSelection },
  showOnlySelection: { shortcut: "Ctrl+Shift+J", run: () => s().showOnly(s().selection), enabled: hasSelection },
  showAll: { shortcut: "Ctrl+Shift+A", run: () => s().showAll(), enabled: () => selectionCount(s().hidden) > 0 },
  invertVisibility: { run: () => s().invertVisibility() },
  restoreVisibility: { run: () => s().restoreVisibility(), enabled: () => s().prevHidden !== s().hidden },
  explorer: { run: () => s().setLeftTab("model"), checked: () => s().leftTab === "model" },
  // Browsers keep Ctrl+W (close the tab): the web demo opens it from the menu and the toolbar.
  displayOptions: { shortcut: isDemo ? undefined : "Ctrl+W", run: dialog("displayOptions") },
  showGrid: {
    shortcut: "Ctrl+D",
    run: () => setOpts({ ...opts(), grid: !opts().grid }),
    checked: () => opts().grid,
  },
  labels: {
    run: () => setOpts(setAll(opts(), "labels", !allOn(opts(), "labels"))),
    checked: () => allOn(opts(), "labels"),
  },
  extrude: {
    run: () => setOpts({ ...opts(), extrudeFrames: !extruded(), extrudeAreas: !extruded() }),
    checked: extruded,
  },
  localAxes: {
    run: () => setOpts(setAll(opts(), "localAxes", !allOn(opts(), "localAxes"))),
    checked: () => allOn(opts(), "localAxes"),
  },
  showMesh: {
    run: () => setOpts({ ...opts(), mesh: !opts().mesh }),
    checked: () => opts().mesh,
  },
  selectByType: { run: dialog("selectType") },
  selectByGroup: { run: dialog("groups") },
  groups: { run: dialog("groups") },
  pierLabels: { run: dialog("pierLabels") },
  spandrelLabels: { run: dialog("spandrelLabels") },
  assignPier: { run: dialog("pierLabels"), enabled: () => hasFrames() || hasAreas() },
  assignSpandrel: { run: dialog("spandrelLabels"), enabled: () => hasFrames() || hasAreas() },

  materials: { run: dialog("materials") },
  sections: { run: dialog("sections") },
  areaSections: { run: dialog("areaSections") },
  patterns: { run: dialog("patterns") },
  cases: { run: dialog("cases") },
  combos: { run: dialog("combos") },

  select: { run: () => s().setTool("select"), checked: () => s().tool === "select" },
  drawJoint: { run: () => s().setTool("joint"), checked: () => s().tool === "joint" },
  drawFrame: { run: () => s().setTool("frame"), checked: () => s().tool === "frame" },
  drawLink: { run: () => s().setTool("link"), checked: () => s().tool === "link" },
  measure: { run: () => s().setTool("measure"), checked: () => s().tool === "measure" },
  drawArea: { run: () => s().setTool("area"), checked: () => s().tool === "area" },
  jointByCoords: { run: dialog("jointCoords") },

  restraints: { run: dialog("restraints"), enabled: hasNodes },
  springs: { run: dialog("springs"), enabled: hasNodes },
  jointLoads: { run: dialog("jointLoads"), enabled: hasNodes },
  frameAssign: { run: dialog("frameAssign"), enabled: hasFrames },
  frameModifiers: { run: dialog("frameModifiers"), enabled: hasFrames },
  frameReleases: { run: dialog("frameReleases"), enabled: hasFrames },
  frameOffsets: { run: dialog("frameOffsets"), enabled: hasFrames },
  frameInsertion: { run: dialog("frameInsertion"), enabled: hasFrames },
  areaInsertion: { run: dialog("areaInsertion"), enabled: hasAreas },
  storyData: { run: dialog("storyData") },
  diaphragms: { run: dialog("diaphragms") },
  massSource: { run: dialog("massSource") },
  pDelta: { run: dialog("pDelta") },
  cracking: { run: dialog("cracking") },
  spectrumFunctions: { run: dialog("spectrumFunctions") },
  lineSpringProps: { run: dialog("lineSpringProps") },
  linkProps: { run: dialog("linkProps") },
  toolbars: { run: dialog("toolbars") },
  sidePanel: { run: () => usePrefs.getState().set({ panelHidden: !usePrefs.getState().panelHidden }), checked: () => !usePrefs.getState().panelHidden },
  areaSpringProps: { run: dialog("areaSpringProps") },
  lineSprings: { run: dialog("lineSprings"), enabled: hasFrames },
  areaSprings: { run: dialog("areaSprings"), enabled: hasAreas },
  jointMasses: { run: dialog("jointMasses"), enabled: hasNodes },
  assignDiaphragm: { run: dialog("assignDiaphragm"), enabled: () => hasNodes() || hasAreas() },
  areaModifiers: { run: dialog("areaModifiers"), enabled: hasAreas },
  frameLoads: { run: dialog("frameLoads"), enabled: hasFrames },
  areaAssign: { run: dialog("areaAssign"), enabled: hasAreas },
  areaLoads: { run: dialog("areaLoads"), enabled: hasAreas },
  areaMesh: { run: dialog("areaMesh"), enabled: hasAreas },
  areaCracking: { run: dialog("areaCracking"), enabled: hasAreas },
  frameCracking: { run: dialog("frameCracking"), enabled: hasFrames },
  frameOutputStations: { run: dialog("frameOutputStations"), enabled: hasFrames },
  loadSets: { run: dialog("loadSets") },
  assignLoadSet: { run: dialog("assignLoadSet"), enabled: hasAreas },
  floorMeshing: { run: dialog("floorMeshing"), enabled: () => hasNodes() || hasFrames() },
  specialJoint: { run: dialog("specialJoint"), enabled: hasNodes },

  run: { shortcut: "F5", run: () => void runAnalysis(), enabled: () => !s().running },
  check: { run: () => s().openDialog("check") },

  showModel: { shortcut: "F4", run: defaultView, checked: () => s().display.mode === "model" },
  showDeformed: { shortcut: "F6", run: display("deformed"), enabled: hasResults, checked: () => s().display.mode === "deformed" },
  showForces: { shortcut: "F7", run: display("forces"), enabled: hasResults, checked: () => s().display.mode === "forces" },
  showModes: { run: display("modes"), enabled: () => !!s().results?.modal, checked: () => s().display.mode === "modes" },
  showShellForces: { run: display("shells"), enabled: hasResults, checked: () => s().display.mode === "shells" },
  showReactions: { shortcut: "F8", run: display("reactions"), enabled: hasResults, checked: () => s().display.mode === "reactions" },
  showLateralLoads: { run: display("lateral"), enabled: () => !!s().results?.cases.some((c) => c.lateral_loads?.length), checked: () => s().display.mode === "lateral" },
  showLoads: { run: dialog("showLoads"), enabled: () => s().model.load_patterns.length > 0 },
  hideLoads: { run: () => s().setDisplay({ loadsPattern: null }), enabled: () => s().display.loadsPattern !== null },
  tables: { shortcut: "Ctrl+T", run: dialog("tables") },

  preferences: { run: dialog("preferences") },
  angleLimits: { run: dialog("angleLimits") },
  beamTorsion: { run: dialog("beamTorsion") },
  analysisOptions: { run: dialog("analysisOptions") },
  // The results worked out after the run (member and shell forces, story results) deleted to free disk space;
  // the primary results stay and the rest are worked out again when shown.
  deleteDerived: {
    run: () =>
      void backend.deleteDerived().then(
        () => {
          s().dropDerivedKinds();
          s().notify(t("msg.derivedDeleted"));
        },
        (e) => s().notify(e instanceof Error ? e.message : String(e), "error"),
      ),
    enabled: () => s().results !== null && backend.kind === "desktop",
  },
  runCases: { run: dialog("runCases") },
  meshSettings: { run: dialog("meshSettings") },

  about: { run: dialog("about") },
  welcome: { run: dialog("welcome") },
} satisfies Record<string, Command>;

export type CommandName = keyof typeof commands;

/** Menu text of a command, in the current language. */
export const cmdLabel = (name: CommandName) => t(`cmd.${name}` as Key);

export const menus: { title: Key; items: (CommandName | "-")[] }[] = [
  { title: "menu.file", items: ["newModel", "open", "openExample", "-", "import", "export", "-", "save", "saveAs"] },
  { title: "menu.edit", items: ["undo", "redo", "-", "del", "-", "move", "replicate", "-", "divideFrames", "mergeFrames", "-", "divideAreas", "mergeFloorAreas", "storeMesh", "removeStoredMesh", "-", "editGrid", "jointCoords"] },
  {
    title: "menu.view",
    items: [
      "view3d",
      "parallel",
      "viewPlan",
      "viewXZ",
      "viewYZ",
      "-",
      "viewUp",
      "viewDown",
      "fit",
      "zoomIn",
      "zoomOut",
      "-",
      "addView",
      "closeView",
      "viewTabs",
      "-",
      "hideSelection",
      "showOnlySelection",
      "invertVisibility",
      "restoreVisibility",
      "showAll",
      "-",
      "displayOptions",
      "toolbars",
      "sidePanel",
      "showGrid",
      "labels",
      "localAxes",
      "extrude",
      "showMesh",
      "explorer",
    ],
  },
  { title: "menu.define", items: ["storyData", "-", "materials", "sections", "areaSections", "diaphragms", "lineSpringProps", "areaSpringProps", "linkProps", "spectrumFunctions", "patterns", "loadSets", "cases", "combos", "massSource", "pDelta", "-", "groups", "pierLabels", "spandrelLabels"] },
  { title: "menu.draw", items: ["select", "drawJoint", "drawFrame", "drawArea", "drawLink", "-", "jointByCoords", "-", "snapOptions", "measure"] },
  { title: "menu.select", items: ["selectByType", "selectByGroup", "-", "selectAll", "clearSelection"] },
  { title: "menu.assign", items: ["restraints", "springs", "jointLoads", "jointMasses", "assignDiaphragm", "specialJoint", "-", "frameAssign", "frameModifiers", "frameReleases", "frameOffsets", "frameOutputStations", "frameInsertion", "lineSprings", "frameLoads", "frameCracking", "-", "areaAssign", "areaModifiers", "areaInsertion", "areaSprings", "areaLoads", "assignLoadSet", "areaMesh", "areaCracking", "-", "floorMeshing", "-", "assignPier", "assignSpandrel"] },
  { title: "menu.analyze", items: ["analysisOptions", "meshSettings", "cracking", "runCases", "-", "run", "check", "-", "deleteDerived"] },
  { title: "menu.display", items: ["showLoads", "hideLoads", "-", "showModel", "showDeformed", "showForces", "showShellForces", "showReactions", "showLateralLoads", "showModes", "-", "tables"] },
  { title: "menu.options", items: ["preferences", "angleLimits", "beamTorsion"] },
  { title: "menu.help", items: isDemo ? ["welcome", "about"] : ["about"] },
];

/** Keyboard shortcut -> command (key names as in KeyboardEvent.key, with Ctrl+/Shift+ prefixes). */
/** "Ctrl+s", "Ctrl+Shift+S", "F3", "Shift+F2": Shift counts with Ctrl, and with keys that are not a character. */
export function keyName(e: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "shiftKey" | "key">) {
  const ctrl = e.ctrlKey || e.metaKey;
  return `${ctrl ? "Ctrl+" : ""}${e.shiftKey && (ctrl || e.key.length > 1) ? "Shift+" : ""}${e.key}`;
}

export const shortcuts: Record<string, CommandName> = {
  "Ctrl+n": "newModel",
  "Ctrl+o": "open",
  "Ctrl+s": "save",
  "Ctrl+Shift+S": "saveAs",
  "Ctrl+z": "undo",
  "Ctrl+y": "redo",
  "Ctrl+Shift+Z": "redo",
  Delete: "del",
  "Ctrl+a": "selectAll",
  PageUp: "viewUp",
  PageDown: "viewDown",
  Home: "fit",
  F3: "fit",
  "Shift+F2": "zoomIn",
  "Shift+F3": "zoomOut",
  "Ctrl+Shift+F1": "viewPlan",
  "Ctrl+Shift+F2": "viewXZ",
  "Ctrl+Shift+F3": "view3d",
  "Ctrl+Shift+J": "showOnlySelection",
  "Ctrl+Shift+A": "showAll",
  F4: "showModel",
  F5: "run",
  F6: "showDeformed",
  F7: "showForces",
  F8: "showReactions",
  "Ctrl+t": "tables",
  "Ctrl+d": "showGrid",
  "Ctrl+m": "move",
  "Ctrl+r": "replicate",
  "Ctrl+w": "displayOptions",
};
