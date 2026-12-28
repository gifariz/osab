// The app's view state kept in the model file's `gui` section (the solver ignores it): the views and how they are
// laid out, where each looks from, the hidden and selected objects, and the results display with its settings.
// Every entry is optional: a file without one opens as before. Moving a view does not mark the model changed; Save
// writes what is shown then.

import type { Id, Model, Vec3 } from "../model/types";
import type { ViewCamera } from "../viewport/Viewport";
import { defaultDisplay, type Display, type DisplayMode } from "./slices/display";
import { SELECTION_KEYS, emptySelection, type Selection } from "./slices/selection";
import type { ViewKind, ViewSpec } from "./slices/views";
import type { Store } from "./store";

// ---- where each view looks from ----

/** The camera each view last had, for views not on screen now (a tab not shown, a file just opened). */
const kept = new WeakMap<ViewSpec, ViewCamera>();
/** The views on screen now: their camera as it is. */
const live = new Map<ViewSpec, () => ViewCamera>();

/** A view on screen reads its camera from `get` (until `forgetLiveCamera` with the same `get`). */
export function liveCamera(spec: ViewSpec, get: () => ViewCamera) {
  live.set(spec, get);
}

/**
 * A view leaves the screen (or shows another view): its camera now is kept for when it shows again. Nothing happens
 * when another place on screen shows the view now (views closed beside it move along).
 */
export function forgetLiveCamera(spec: ViewSpec, get: () => ViewCamera) {
  if (live.get(spec) !== get) return;
  kept.set(spec, get());
  live.delete(spec);
}

/** The camera of a view: as it is on screen, else as last kept (null: never placed, the view fits the model). */
export function cameraOf(spec: ViewSpec): ViewCamera | null {
  return live.get(spec)?.() ?? kept.get(spec) ?? null;
}

/** The camera kept for a view (one read from a file, or the one it had when it left the screen). */
export const keptCamera = (spec: ViewSpec): ViewCamera | null => kept.get(spec) ?? null;

// ---- the file's entries ----

export interface SavedView {
  kind: ViewKind;
  at: number;
  camera?: ViewCamera;
}

/** The display's settings kept in the file (its options are `gui.viewOptions`). */
const DISPLAY_KEYS = [
  "mode", "caseId", "component", "scale", "showValues", "tensionSide", "loadsPattern", "loadTypes", "shellComponent", "averaged",
  "crackedDir", "crackedShow", "crackedOf", "modeCase", "modeNumber", "bucklingCase", "bucklingMode", "animate", "animateDeformed",
  "decimals", "reactionComponents", "contourRange", "deformedContour", "hideAbsentStages",
] as const satisfies readonly (keyof Display)[];
type SavedDisplay = Partial<Pick<Display, (typeof DISPLAY_KEYS)[number]>>;

const MODES: readonly DisplayMode[] = ["model", "deformed", "forces", "shells", "cracked", "reactions", "hinges", "lateral", "modes", "buckling"];
const KINDS: readonly ViewKind[] = ["3d", "plan", "elev-xz", "elev-yz"];
/** Display settings that may be null (none chosen, Auto), and the type of their other values. */
const NULLABLE: Record<string, "string" | "number" | "range"> = { caseId: "string", loadsPattern: "string", modeCase: "string", bucklingCase: "string", decimals: "number", contourRange: "range" };

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const isVec3 = (v: unknown): v is Vec3 => Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === "number" && Number.isFinite(x));

function readCamera(raw: unknown): ViewCamera | undefined {
  const c = raw as Partial<ViewCamera> | null;
  if (!c || typeof c !== "object" || !isVec3(c.target) || !isVec3(c.forward) || !isVec3(c.up) || !(typeof c.half === "number" && c.half > 0 && Number.isFinite(c.half))) return undefined;
  return { target: [...c.target], forward: [...c.forward], up: [...c.up], half: c.half };
}

function writeSelection(sel: Selection): Partial<Selection> | undefined {
  const out = Object.fromEntries(SELECTION_KEYS.filter((k) => sel[k].length).map((k) => [k, [...sel[k]]]));
  return Object.keys(out).length ? out : undefined;
}

/** The objects of a saved list that the model has (unknown and repeated ids are left out). */
function readSelection(raw: unknown, m: Model): Selection {
  if (!raw || typeof raw !== "object") return emptySelection;
  const ids: Record<(typeof SELECTION_KEYS)[number], Set<Id>> = {
    nodes: new Set(m.nodes.map((n) => n.id)),
    frames: new Set(m.frames.map((f) => f.id)),
    links: new Set(m.links.map((l) => l.id)),
    areas: new Set(m.areas.map((a) => a.id)),
  };
  const r = raw as Record<string, unknown>;
  const list = (k: (typeof SELECTION_KEYS)[number]) => (Array.isArray(r[k]) ? [...new Set((r[k] as unknown[]).map(String))].filter((id) => ids[k].has(id)) : []);
  return { nodes: list("nodes"), frames: list("frames"), links: list("links"), areas: list("areas") };
}

/** What Save writes of the app's view state, from the store as it is (the cameras as the views show them now). */
export function viewStateOf(s: Pick<Store, "views" | "activeView" | "viewLayout" | "hidden" | "selection" | "display">) {
  const list: SavedView[] = s.views.map((v) => {
    const camera = cameraOf(v);
    return { kind: v.kind, at: v.at, ...(camera ? { camera } : {}) };
  });
  const def = defaultDisplay();
  const display = Object.fromEntries(DISPLAY_KEYS.filter((k) => !same(s.display[k], def[k])).map((k) => [k, structuredClone(s.display[k])])) as SavedDisplay;
  return {
    // The views (`gui.views`), the active one and how several are shown.
    views: list,
    activeView: s.activeView,
    viewLayout: s.viewLayout,
    hidden: writeSelection(s.hidden),
    selection: writeSelection(s.selection),
    display: Object.keys(display).length ? display : undefined,
  };
}

/** The model with the app's view state in `gui` (entries with nothing to keep are left out). */
export function withViewState(m: Model, s: Parameters<typeof viewStateOf>[0]): Model {
  const state = viewStateOf(s);
  const gui: Record<string, unknown> = { ...m.gui };
  for (const [k, v] of Object.entries(state)) {
    if (v === undefined) delete gui[k];
    else gui[k] = v;
  }
  return { ...m, gui };
}

/** The views a file keeps (null: none, or none usable), with the cameras they had kept for when they are shown. */
function readViews(gui: Record<string, unknown>): { views: ViewSpec[]; activeView: number; viewLayout: "side" | "tabs" } | null {
  if (!Array.isArray(gui.views)) return null;
  const views: ViewSpec[] = [];
  for (const item of gui.views.slice(0, 4)) {
    const v = item as Partial<SavedView> | null;
    if (!v || !KINDS.includes(v.kind as ViewKind) || typeof v.at !== "number" || !Number.isFinite(v.at)) continue;
    const spec: ViewSpec = { kind: v.kind as ViewKind, at: v.at };
    const camera = readCamera(v.camera);
    if (camera) kept.set(spec, camera);
    views.push(spec);
  }
  if (!views.length) return null;
  const a = gui.activeView;
  const active = typeof a === "number" && Number.isInteger(a) && a >= 0 && a < views.length ? a : 0;
  return { views, activeView: active, viewLayout: gui.viewLayout === "tabs" ? "tabs" : "side" };
}

/** The display settings a file keeps that are fit to use (the results view shown, `mode`, is `savedMode`'s). */
function readDisplay(raw: unknown, m: Model): Partial<Display> {
  if (!raw || typeof raw !== "object") return {};
  const def = defaultDisplay();
  const r = raw as Record<string, unknown>;
  const out: Record<string, unknown> = {};
  for (const k of DISPLAY_KEYS) {
    if (k === "mode" || !(k in r)) continue;
    const v = r[k];
    const range = (x: unknown) => !!x && typeof x === "object" && Number.isFinite((x as { min?: unknown }).min) && Number.isFinite((x as { max?: unknown }).max);
    const kind = NULLABLE[k];
    const ok =
      v === null ? !!kind
      : kind ? (kind === "range" ? range(v) : typeof v === kind)
      : Array.isArray(def[k]) ? Array.isArray(v) && v.every((x) => typeof x === "string")
      : typeof v === typeof def[k] && (typeof v !== "number" || Number.isFinite(v));
    if (ok) out[k] = structuredClone(v);
  }
  // The loads drawn: of a load pattern the model has.
  if (typeof out.loadsPattern === "string" && !m.load_patterns.some((c) => c.id === out.loadsPattern)) delete out.loadsPattern;
  return out as Partial<Display>;
}

/**
 * The store's view state from a model's file (what `load` sets): the views (their cameras kept for when they show),
 * the hidden and selected objects, and the display settings. An entry the file lacks is left to `load`'s defaults.
 */
export function readViewState(m: Model): Partial<Store> {
  const gui = (m.gui ?? {}) as Record<string, unknown>;
  const out: Partial<Store> = {};
  const views = readViews(gui);
  if (views) Object.assign(out, views, { view: views.views[views.activeView] });
  if (gui.hidden) out.hidden = readSelection(gui.hidden, m);
  if (gui.selection) {
    const hidden = new Set(SELECTION_KEYS.flatMap((k) => (out.hidden?.[k] ?? []).map((id) => `${k}:${id}`)));
    const sel = readSelection(gui.selection, m);
    out.selection = Object.fromEntries(SELECTION_KEYS.map((k) => [k, sel[k].filter((id) => !hidden.has(`${k}:${id}`))])) as unknown as Selection;
  }
  const display = readDisplay(gui.display, m);
  if (Object.keys(display).length) out.display = display as Display;
  return out;
}

/** The results view a file was saved showing (shown again once its results are there); null: the model. */
export function savedMode(m: Model): DisplayMode | null {
  const mode = ((m.gui as Record<string, unknown> | undefined)?.display as { mode?: unknown } | undefined)?.mode;
  return MODES.includes(mode as DisplayMode) && mode !== "model" ? (mode as DisplayMode) : null;
}
