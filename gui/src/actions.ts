// User actions that need the backend (solver, files) or touch several parts of the state.

import { unfoldPane, usePrefs } from "./state/prefs";
import { runCommand } from "./commands/registry";
import { t, type Key } from "./i18n";
import { editErrorText } from "./i18n/editError";
import { BackendError, backend, osabName, textFilter, type TextFormat } from "./ipc/backend";
import { useConvert } from "./state/convert";
import { caseStatus } from "./model/caseStatus";
import { checkModel } from "./model/check";
import { gbTexts, usableGb } from "./model/runChecks";
import { EXAMPLES, exampleModel } from "./examples/examples";
import { EditError, modelForRun, newModel, resultsToDelete, withStories, type NewModelOptions } from "./model/ops";
import { userMeshOf } from "./model/storedMesh";
import type { Id, Model, ResultKind, SolverError, UserMesh, Vec3 } from "./model/types";
import { caseIndex, resultLabel } from "./scene/buildResultsScene";
import { hasKind, kindsOfCase } from "./ipc/resultCases";
import { valuesGone } from "./ipc/valuesGone";
import { inView } from "./scene/view";
import { defaultViewOptions, type ViewOptions } from "./scene/viewOptions";
import { create } from "zustand";
import { acceptanceFingerprint, hasAcceptanceInputs } from "./state/slices/results";
import { useStore, type DisplayMode, type Store } from "./state/store";
import { savedMode, withViewState } from "./state/viewState";
import { busy } from "./state/busy";
import { isTimeEffectsWarning } from "./model/creep";
import { judged } from "./model/equilibrium";
import { statusText } from "./ui/caseStatus";
import { cachedStepTable, stepTableFor } from "./ui/stepTables";

/** Preloads step tables of staged cases so labels and inventory are ready synchronously. */
function preloadStageTables(r: import("./model/types").Results) {
  const run = get().resultsRun;
  const ids = [...new Set(r.cases.filter((c) => c.steps?.coordinate === "stage").map((c) => c.id))];
  for (const id of ids) void stepTableFor(r, id, run);
}

/** Mouse position in model coordinates, for the status bar (kept apart to avoid re-rendering the app). */
/** The cursor's point in the view, whether it snapped, and the joint it snapped to on a deformed shape (its own
 * position, not where the deformed shape draws it). */
export const useCursor = create<{ p: Vec3 | null; snapped: boolean; joint: Vec3 | null }>(() => ({ p: null, snapped: false, joint: null }));

const get = () => useStore.getState();

const actionErrorText = (e: unknown): string =>
  e instanceof BackendError ? e.message : e instanceof EditError ? `${e.name}: ${editErrorText(e)}` : String(e);

export async function confirmDiscard(): Promise<boolean> {
  if (!get().dirty) return true;
  return backend.confirm(t("msg.unsaved", { name: get().fileName }), t("msg.unsavedTitle"));
}

export async function createModel(o: NewModelOptions) {
  return createModelFrom(newModel(o));
}

/** Brings a model without saved results on screen: the results of the one before go. */
function show(m: Model, name: string) {
  get().load(m, name, null);
  void backend.leaveResults();
}

/** Replaces the model with a new one (File > New Model), after asking about unsaved changes. */
export async function createModelFrom(m: Model) {
  if (!(await confirmDiscard())) return false;
  show(m, "Untitled.osab");
  return true;
}

function notifyOpened(openedText: string, loadNotice: Store["notice"]) {
  if (loadNotice) {
    get().notify(`${openedText} ${loadNotice.text}`, loadNotice.level, loadNotice.sticky);
  } else {
    get().notify(openedText);
  }
}

export async function openFile(path?: string) {
  if (!(await confirmDiscard())) return;
  try {
    const f = await busy("opening", () => backend.openModel(path));
    if (!f) return;
    get().load(f.model, f.name, f.path);
    const loadNotice = get().notice;
    if (f.results) {
      get().setResults(f.results);
      preloadStageTables(f.results);
      // The results view the file was saved showing.
      const mode = savedMode(f.model);
      if (mode) get().setDisplay({ mode, contourRange: get().display.contourRange });
    }
    notifyOpened(t(f.results ? "msg.openedWithResults" : "msg.opened", { name: f.name }), loadNotice);
  } catch (e) {
    get().notify(actionErrorText(e), "error", false, aboveBrowserLimit(e));
  }
}

/** The browser version's limits (a model file's size, an analysis's joints): their messages offer the Windows app. */
const aboveBrowserLimit = (e: unknown) => e instanceof BackendError && (e.report.kind === "file_too_big" || e.report.kind === "too_big");

/** A converter error as the app says it: a file that is no text model, or the converter's own reason. */
function convertMessage(e: unknown, key: "err.import" | "err.export"): string {
  if (aboveBrowserLimit(e)) return actionErrorText(e);
  if (e instanceof BackendError) return e.report.kind === "not_text_model" ? t("err.importNotText") : t(key, { detail: e.message });
  return t(key, { detail: actionErrorText(e) });
}

/** File > Import: reads a text model and shows its report; the model opens from there (Open model). */
export async function importFile() {
  if (!(await confirmDiscard())) return;
  try {
    const f = await busy("opening", () => backend.importModel());
    if (!f) return;
    useConvert.setState({ imported: f });
    get().openDialog("importReport");
  } catch (e) {
    get().notify(convertMessage(e, "err.import"), "error", false, aboveBrowserLimit(e));
  }
}

/** Opens the model of the import report shown, as a new model file (never over the text model). */
export function openImported() {
  const f = useConvert.getState().imported;
  if (!f) return;
  const name = osabName(f.name.replace(/\.[^.]*$/, ""));
  show(f.model, name);
  const loadNotice = get().notice;
  useConvert.setState({ imported: null });
  get().openDialog(null);
  notifyOpened(t("msg.opened", { name: f.name }), loadNotice);
}

/** File > Export: writes the model as a text model, saves it and shows the report. */
export async function exportText(format: TextFormat, stories: string[]) {
  const s = get();
  try {
    // The model as Save writes it.
    const r = await busy("saving", () => backend.exportModel(fileModel(s), format, stories));
    const filter = textFilter(format);
    const name = `${s.fileName.replace(/\.[^.]*$/, "")}.${filter.extensions[0]}`;
    const saved = await backend.saveFile(name, new TextEncoder().encode(r.text), filter);
    if (!saved) return;
    useConvert.setState({ exported: { name: saved, report: r.report } });
    get().openDialog("exportReport");
    get().notify(t("msg.exported", { path: saved }));
  } catch (e) {
    get().notify(convertMessage(e, "err.export"), "error");
  }
}

/** File > Open Example: loads one of the bundled benchmark models. */
export async function openExample(id: string) {
  const ex = EXAMPLES.find((e) => e.id === id);
  if (!ex || !(await confirmDiscard())) return;
  show(exampleModel(ex), ex.file);
  const loadNotice = get().notice;
  get().openDialog(null);
  notifyOpened(t("msg.opened", { name: ex.file }), loadNotice);
}

const fetching = new Set<string>();

/** The kinds of results each display needs (primary always: the status bar shows a joint's displacements). */
export function kindsForDisplay(mode: DisplayMode): ResultKind[] {
  switch (mode) {
    case "deformed":
    case "forces":
      return ["primary", "frames"];
    case "shells":
    case "cracked":
      return ["primary", "shells"];
    case "reactions":
    case "hinges":
    case "lateral":
      return ["primary"];
    default:
      return [];
  }
}

/**
 * Results on request: fetches the kinds of the case with this key that a view or table is about to show and that
 * are not here yet, each once. A block the results cannot give any more (the model file changed since they were
 * saved) offers a new run.
 */
export async function loadCase(key: string | null, kinds: ResultKind[]) {
  const s = get();
  const r = s.results;
  if (!r) return;
  const i = caseIndex(r, key);
  if (i < 0) return;
  const c = r.cases[i];
  // The time slider's step: its displacements are all it has, and it is no result of the run to ask for.
  if (c.transient) return;
  const has = kindsOfCase(r, c);
  const run = s.resultsRun;
  for (const kind of kinds) {
    if (!has.includes(kind) || hasKind(get().results?.cases[i] ?? c, kind)) continue;
    const tag = `${run}:${i}:${kind}`;
    if (fetching.has(tag)) continue;
    fetching.add(tag);
    try {
      const part = await busy("loadingResults", () => backend.resultKind(i, kind), t("status.busy.kind", { kind: t(`status.kind.${kind}` as Key), case: resultLabel(c, s.model, cachedStepTable(r, c.id, run)) }));
      get().putCaseKind(run, i, kind, part);
    } catch (e) {
      if (get().resultsRun !== run) return;
      if (e instanceof BackendError && e.report.kind === "stale") {
        if (await backend.confirm(t("msg.resultsStale"), t("msg.resultsStaleTitle"))) await runAnalysis();
      } else get().notify(valuesGone(e), "error");
      return;
    } finally {
      fetching.delete(tag);
    }
  }
}

/** Fetches acceptance ratios for the current run and model limits/checks when needed (never computed in TS). */
export async function loadAcceptance() {
  const s = get();
  if (!s.results || !hasAcceptanceInputs(s.model)) return null;
  const run = s.resultsRun;
  const sig = acceptanceFingerprint(s.model);
  if (s.acceptance && s.acceptanceSig === sig) return s.acceptance;
  const tag = `acc:${run}:${sig}`;
  if (fetching.has(tag)) return null;
  fetching.add(tag);
  try {
    const acc = await busy("loadingResults", () => backend.acceptance(s.model), t("status.busy.acceptance"));
    get().setAcceptance(run, sig, acc);
    return acc;
  } catch (e) {
    if (get().resultsRun !== run) return null;
    const kind = e instanceof BackendError ? e.report.kind : null;
    const message = e instanceof Error ? e.message : String(e);
    get().setAcceptanceError(run, { kind, message });
    if (kind === "no_results") get().notify(t("msg.caseGone"), "error");
    else get().notify(message, "error");
    return null;
  } finally {
    fetching.delete(tag);
  }
}

/** Fetches the shape of buckling mode `mode` (1-based) of buckling case `id` (null: the first) when it is not here yet. */
export async function loadBuckling(id: string | null, mode: number) {
  const s = get();
  const all = s.results?.buckling ?? [];
  const k = Math.max(0, all.findIndex((b) => b.id === id));
  const b = all[k];
  const i = b ? Math.max(0, b.modes.findIndex((m) => m.mode === mode)) : -1;
  if (!b || !b.modes[i]?.pending) return;
  const run = s.resultsRun;
  const tag = `${run}:buckling:${k}:${i}`;
  if (fetching.has(tag)) return;
  fetching.add(tag);
  try {
    get().putBucklingShape(run, k, i, await busy("loadingResults", () => backend.bucklingShape(k, i)));
  } catch (e) {
    if (get().resultsRun === run) get().notify(valuesGone(e), "error");
  } finally {
    fetching.delete(tag);
  }
}

/**
 * Fetches the shape of mode `modeNumber` (1-based) of modal case `modeCase` (null: the first) when it is not here yet
 * (a view is about to show it).
 */
export async function loadMode(modeNumber: number, modeCase: string | null = null) {
  const s = get();
  const k = modeCase === null ? -1 : (s.results?.other_modal ?? []).findIndex((mr) => mr.id === modeCase);
  const other = k >= 0 ? k : undefined;
  const modes = (other === undefined ? s.results?.modal : s.results?.other_modal?.[other])?.modes;
  if (!modes?.length) return;
  const found = modes.findIndex((m) => m.mode === modeNumber);
  const i = found >= 0 ? found : 0;
  if (!modes[i].pending) return;
  const run = s.resultsRun;
  const tag = `${run}:mode:${other ?? ""}:${i}`;
  if (fetching.has(tag)) return;
  fetching.add(tag);
  try {
    get().putModeShape(run, i, await busy("loadingResults", () => backend.modeShape(i, other)), other);
  } catch (e) {
    if (get().resultsRun === run) get().notify(valuesGone(e), "error");
  } finally {
    fetching.delete(tag);
  }
}

/** The model with the view's display options in `gui.viewOptions` (left out while they are the defaults). */
export function withViewOptions(m: Model, options: ViewOptions): Model {
  if (JSON.stringify(options) !== JSON.stringify(defaultViewOptions())) return { ...m, gui: { ...m.gui, viewOptions: options } };
  if (!m.gui || !("viewOptions" in m.gui)) return m;
  const { viewOptions: _, ...gui } = m.gui;
  return { ...m, gui };
}

/** The model as Save writes it: its labels, display options and the app's view state with it. */
export const fileModel = (s: Store): Model => withViewState(withViewOptions(withStories(s.model), s.display.options), s);

export async function saveFile(saveAs = false) {
  const s = get();
  try {
    // The results shown belong to the model as it is (any edit clears them): they are saved with it.
    // With the view state as shown now (views and where they look from, hidden and selected objects, the display).
    const r = await busy("saving", () => backend.saveModel(fileModel(s), saveAs ? null : s.filePath, s.fileName, s.results !== null));
    if (!r) return;
    const failed = r.resultsNotSaved;
    // Results whose folder holds others now can never be saved: nothing is left to ask about.
    const replaced = failed?.kind === "results_replaced";
    get().markSaved(r.name, r.path, !failed || replaced);
    if (!failed) return get().notify(t("msg.saved", { name: r.name }));
    if (replaced) return get().notify(t("msg.resultsReplacedNotSaved", { name: r.name }), "error");
    const folder = `${r.name.replace(/\.[^.]*$/, "")}.results`;
    const held = failed.kind === "results_held";
    get().notify(held ? t("msg.resultsHeld", { name: r.name, folder }) : t("msg.resultsNotSaved", { name: r.name, reason: failed.message }), "error");
  } catch (e) {
    get().notify(actionErrorText(e), "error");
  }
}

/**
 * Edit > Store Mesh: keeps the current auto mesh of the selected areas in the model (user mesh), so
 * it stays fixed whatever the mesh settings. Openings, null areas and Membrane floors have none to keep.
 */
export async function storeSelectedMeshes() {
  const s = get();
  const model = s.model;
  try {
    const view = await busy("meshing", () => backend.mesh(model));
    if (get().model !== model) return;
    const meshes = new Map<Id, UserMesh>();
    for (const id of s.selection.areas) {
      const um = userMeshOf(model, view.mesh, id);
      if (um) meshes.set(id, um);
    }
    if (!meshes.size) return get().notify(t("msg.noMeshToStore"), "error");
    if (runCommand("areas.storeMeshes", { meshes: [...meshes].map(([area, mesh]) => ({ area, mesh })) })) get().notify(t("msg.meshStored", { list: [...meshes.keys()].join(", ") }));
  } catch (e) {
    get().notify(actionErrorText(e), "error");
  }
}

/** Runs the analysis. Pre-run errors stop it; warnings are shown with the option to run anyway.
 * `fromStart`: ignore any saved restart point in the results folder and run from the beginning. */
export async function runAnalysis(ignoreWarnings = false, force = false, fromStart = false) {
  const s = get();
  if (s.running) return;
  // Notes only inform (shown in Check Model); they do not hold up a run.
  const issues = checkModel(s.model).filter((i) => i.level !== "note");
  const errors = issues.filter((i) => i.level === "error");
  if (errors.length || (!ignoreWarnings && issues.length)) {
    s.setHighlight({ nodes: issues.flatMap((i) => i.nodes ?? []), frames: issues.flatMap((i) => i.frames ?? []) });
    s.openDialog("check");
    return;
  }
  s.setRunning(true);
  s.setHighlight({ nodes: [], frames: [] });
  s.setRunLog([]);
  try {
    const restartEveryMinutes = usePrefs.getState().restartEveryMin;
    const results = await backend.analyze(
      withStories(modelForRun(s.model, s.results)),
      force,
      s.filePath,
      (lines) => get().addRunLogLines(lines),
      { resume: !fromStart, restartEveryMinutes },
    );
    if (get().loadId !== s.loadId) return get().notify(t("msg.runLeft", { name: s.fileName }), "info");
    if (get().model !== s.model) return; // edited while running
    get().setResults(results);
    preloadStageTables(results);
    // Envelopes (max/min) have no equilibrium check.
    const ok = results.cases.every((c) => !c.equilibrium || judged(c.equilibrium).ok);
    get().setDisplay({ mode: "deformed" });
    get().setLeftTab("results");
    unfoldPane("results");
    const unstable = results.instabilities ?? [];
    const failed = results.failed ?? [];
    // Cases whose results are not of their whole load (a nonlinear static case that stopped, and what rests on it).
    const partial = [...new Set(results.cases.map((c) => c.id))].flatMap((id) => {
      const status = caseStatus(s.model, results, id);
      return status.kind === "stopped" || status.kind === "stoppedEarly" || status.kind === "afterStopped" ? [`${id}: ${statusText(status)}`] : [];
    });
    const fastWarnings = results.notes.filter(
      (n) =>
        n.includes("its modes hold only ") ||
        n.includes("its modes hold under ") ||
        n.includes("do not follow the links' forces closely") ||
        isTimeEffectsWarning(n),
    );
    if (failed.length) {
      get().notify(t("msg.casesFailed", { list: failed.map((f) => `${f.case}: ${f.reason}`).join("; ") }), "error", true);
    } else if (partial.length) {
      get().notify(t("msg.casesStopped", { list: partial.join("; ") }), "error", true);
    } else if (unstable.length) {
      // Marked in the view (highlighted) and named; the Unstable Joints table lists them all.
      get().setHighlight({ nodes: [...new Set(unstable.map((u) => u.node))], frames: [] });
      const shown = unstable.slice(0, 5).map((u) => t("msg.unstableOne", { node: u.node, dof: u.dof, digits: u.digits_lost.toFixed(1) }));
      get().notify(t("msg.unstable", { n: unstable.length, list: shown.join(", ") + (unstable.length > 5 ? ", …" : "") }), "error", true);
    } else if (fastWarnings.length) {
      get().notify(fastWarnings.join(" "), "error", true);
    } else get().notify(ok ? t("msg.analysisOk") : t("msg.analysisBad"), ok ? "info" : "error");
  } catch (e) {
    const report: SolverError = e instanceof BackendError ? e.report : { kind: "unknown", message: actionErrorText(e) };
    const left = get().loadId !== s.loadId;
    if (!left) get().setResults(null);
    if (left || report.kind === "left" || report.kind === "left_saved") {
      // Another model is on screen: its results and messages stay, and what became of this run is said with its name.
      const name = s.fileName;
      if (report.kind === "left_saved") get().notify(t("msg.runLeftSaved", { name }), "info");
      else if (report.kind === "left") get().notify(t("msg.runLeft", { name }), "info");
      else get().notify(t("msg.runLeftFailed", { name, reason: report.kind === "stopped" ? t("msg.runStopped") : report.message }), report.kind === "stopped" ? "info" : "error");
      return;
    }
    if (report.kind === "too_big_for_memory") {
      // The estimate says the analysis will not fit: say so, and let the user run it anyway.
      // The figures the solver compares: the need, and what a run may use of the free memory.
      const free = report.free_gb ?? 0;
      const [needed, usable] = report.needed_gb === undefined ? ["?", "?"] : gbTexts(report.needed_gb, usableGb(free));
      const message = t("msg.tooBigForMemory", { needed, free: free.toFixed(1), usable });
      get().notify(message, "error");
      refusedRun(message);
      tooBig = message;
      return;
    }
    if (report.node) get().setHighlight({ nodes: [report.node], frames: [] });
    if (report.kind === "stopped") {
      const tail = get().runLog.slice(-3).filter((l) => l.trim().length > 0).join(" | ");
      const msg = tail ? t("msg.runStoppedAt", { where: tail }) : t("msg.runStopped");
      get().notify(msg, "info", !!tail);
      if (tail) {
        useStore.setState({ messages: [msg] });
        get().setLeftTab("results");
        unfoldPane("results");
      }
    } else {
      get().notify(report.message, "error", false, aboveBrowserLimit(e));
      refusedRun(report.message);
    }
  } finally {
    get().setRunning(false);
    if (tooBig) {
      const message = tooBig;
      tooBig = null;
      const ask = `${message}\n\n${t("msg.tooBigForMemoryAsk")}`;
      if (await backend.confirm(ask, t("msg.tooBigForMemoryTitle"))) await runAnalysis(true, true);
    }
  }
}

/** A run the solver refused or that failed: its message stays in the Results pane's Messages (the notice goes
 * after a few seconds), and the pane is shown. */
function refusedRun(message: string) {
  useStore.setState({ messages: [t("msg.runRefused", { message })] });
  get().setLeftTab("results");
  unfoldPane("results");
}

/** The message of a run that stopped because it would not fit in memory: the user is then asked whether to
 * run it anyway. */
let tooBig: string | null = null;

/** Deletes the results of these cases (Analyze > Load Cases to Run) and of what is made from them. */
export async function deleteCaseResults(ids: Id[]) {
  const s = get();
  if (!s.results) return;
  const del = resultsToDelete(s.model, ids);
  const indices = s.results.cases.flatMap((c, i) => (del.ids.has(c.id) ? [i] : []));
  const modal = del.modal && s.results.modal !== undefined;
  if (!indices.length && !modal) return;
  try {
    await backend.deleteResults(indices, modal);
    get().dropResults(indices, modal);
  } catch (e) {
    get().notify(actionErrorText(e), "error");
  }
}

export function selectAllInView() {
  const s = get();
  const m = s.model;
  const inViewNodes = new Set(m.nodes.filter((n) => inView([n.x, n.y, n.z], s.view)).map((n) => n.id));
  const hiddenNodes = new Set(s.hidden.nodes);
  const hiddenFrames = new Set(s.hidden.frames);
  const hiddenLinks = new Set(s.hidden.links);
  const hiddenAreas = new Set(s.hidden.areas);
  const nodes = [...inViewNodes].filter((n) => !hiddenNodes.has(n));
  const shown = (ends: Id[]) => inViewNodes.has(ends[0]) && inViewNodes.has(ends[1]);
  const frames = m.frames.filter((e) => shown(e.nodes) && !hiddenFrames.has(e.id)).map((e) => e.id);
  const links = m.links.filter((l) => shown(l.nodes) && !hiddenLinks.has(l.id)).map((l) => l.id);
  const areas = m.areas.filter((a) => a.nodes.every((n) => inViewNodes.has(n)) && !hiddenAreas.has(a.id)).map((a) => a.id);
  useStore.setState({ selection: { nodes, frames, links, areas } });
}

/** Moves a joint, then lets the solver re-apply the end order to its members. */
export async function moveJoint(id: Id, p: Vec3) {
  if (!runCommand("joint.move", { id, position: p })) return;
  const moved = get().model;
  try {
    const o = await backend.orient(moved);
    if (get().model !== moved) return;
    // Links follow the end order too (silently: they carry no loads or angle).
    const linksTurned =
      JSON.stringify(o.model.links) !== JSON.stringify(moved.links) ||
      JSON.stringify(o.model.areas) !== JSON.stringify(moved.areas);
    if (o.reversed.length || linksTurned) runCommand("model.orient", { model: o.model });
    if (o.reversed.length) get().notify(t("msg.reversed", { ids: o.reversed.join(", ") }));
  } catch (e) {
    get().notify(actionErrorText(e), "error");
  }
}
