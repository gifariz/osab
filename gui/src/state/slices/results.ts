import { LOADED_CASES, LOADED_MODES, headOf, pendingCase, withKind } from "../../ipc/resultCases";
import type { AcceptanceResults, CaseResult, MeshInfo, ModeShape, Model, ResultKind, Results } from "../../model/types";
import type { SliceCreator } from "../store";

/** Whether `model` has any acceptance checks or component limits (mirrors `osab_design::acceptance::has_acceptance_inputs`). */
export function hasAcceptanceInputs(model: Model): boolean {
  if (model.acceptance?.checks?.length) return true;
  if ((model.link_properties ?? []).some((p) => p.nonlinear && Object.values(p.nonlinear).some((l) => "limits" in l && l.limits && Object.keys(l.limits).length > 0))) return true;
  if ((model.hinge_properties ?? []).some((p) => p.limits && Object.keys(p.limits).length > 0)) return true;
  if (model.materials.some((m) => m.nonlinear?.limits && Object.keys(m.nonlinear.limits).length > 0)) return true;
  return false;
}

/** Fingerprint of the model fields that affect acceptance ratios (limits, limit_states, acceptance checks). */
export function acceptanceFingerprint(model: Model): string {
  return JSON.stringify({
    limit_states: model.limit_states ?? [],
    acceptance: model.acceptance ?? null,
    link_limits: (model.link_properties ?? []).map((p) => [p.id, p.nonlinear ? Object.entries(p.nonlinear).map(([d, l]) => [d, "limits" in l ? (l.limits ?? null) : null]) : null]),
    hinge_limits: (model.hinge_properties ?? []).map((p) => [p.id, p.limits ?? null]),
    material_limits: model.materials.map((m) => [m.id, m.nonlinear?.limits ?? null]),
  });
}

/** Maximum lines kept in the Run Log dialog window so 100,000+ progress lines stay fast (full log is written to `<model>.log`). */
export const RUN_LOG_MAX_LINES = 2000;

/** Reason the last acceptance fetch for the current run failed. */
export interface AcceptanceError {
  kind: string | null;
  message: string;
}

export interface ResultsSlice {
  results: Results | null;
  /** Goes up with every new set of results (a run, or results opened with the model). */
  resultsRun: number;
  /** Acceptance results for the current run and model limits/checks; null until fetched or when out of date. */
  acceptance: AcceptanceResults | null;
  /** Fingerprint of the model's limits/checks when `acceptance` was computed. */
  acceptanceSig: string | null;
  /** Set when the last acceptance fetch for the current run failed; null otherwise. */
  acceptanceError: AcceptanceError | null;
  /** Indices of the cases whose values are loaded, most recent last (results on demand). */
  loadedCases: number[];
  /** The modes whose shapes are loaded, most recent last: a mode's index in the first modal case, or "k:i" for
   * mode i of the k-th modal case after the first. */
  loadedModes: (number | string)[];
  /** The analysis mesh of the current model (View > Show Analysis Mesh), fetched on demand. */
  meshView: MeshInfo | null;
  running: boolean;
  /** Solver notes from the last run. */
  messages: string[];
  /** The run log of the last run, line by line (bounded to `RUN_LOG_MAX_LINES` latest lines). */
  runLog: string[];
  /** Number of earlier run-log lines omitted from the window when the log exceeds `RUN_LOG_MAX_LINES`. */
  runLogDropped: number;
  setRunLog(lines: string[]): void;
  addRunLog(line: string): void;
  addRunLogLines(lines: string[]): void;
  /** Drops the results of the cases at `indices` (and with `modal` the modal results); the rest stay. */
  dropResults(indices: number[], modal: boolean): void;
  setResults(results: Results | null): void;
  /** A case's values, fetched for results on demand; the oldest loaded case beyond a few is dropped again. */
  /** A kind of a case's values, fetched for run `run` (dropped when the results changed since). */
  putCaseKind(run: number, index: number, kind: ResultKind, values: Partial<CaseResult>): void;
  /** The kinds worked out after the run were deleted: every case keeps its primary results only. */
  dropDerivedKinds(): void;
  /** Stores acceptance results computed for `run` and model fingerprint `sig`. */
  setAcceptance(run: number, sig: string, acc: AcceptanceResults | null): void;
  /** Stores why fetching acceptance for `run` failed (or clears it with null). */
  setAcceptanceError(run: number, error: AcceptanceError | null): void;
  /** A mode's shape, fetched when a view shows the mode; the oldest loaded shape beyond a few is dropped again. */
  /** A mode's shape: mode `index` of the first modal case, or (with `other`) of the `other`-th modal case after it. */
  putModeShape(run: number, index: number, shape: ModeShape, other?: number): void;
  setMeshView(mesh: MeshInfo | null): void;
  /** A buckling mode's shape (mode index `i` of the `k`-th buckling case), fetched when a view shows it. */
  putBucklingShape(run: number, k: number, i: number, shape: ModeShape): void;
  /** The time slider's step of case `id` (a saved step without kept values): its displacements as a transient result, shown. */
  putStepView(run: number, id: string, number: number, shape: ModeShape): void;
  setRunning(r: boolean): void;
}

export const createResultsSlice: SliceCreator<ResultsSlice> = (set, get) => ({
    results: null,
    resultsRun: 0,
    acceptance: null,
    acceptanceSig: null,
    acceptanceError: null,
    loadedCases: [],
    loadedModes: [],
    meshView: null,
    running: false,
    messages: [],
    runLog: [],
    runLogDropped: 0,

    setRunLog(lines) {
      if (lines.length > RUN_LOG_MAX_LINES) {
        set({ runLog: lines.slice(lines.length - RUN_LOG_MAX_LINES), runLogDropped: lines.length - RUN_LOG_MAX_LINES });
      } else {
        set({ runLog: lines, runLogDropped: 0 });
      }
    },

    addRunLog(line) {
      get().addRunLogLines([line]);
    },

    addRunLogLines(incoming) {
      if (!incoming.length) return;
      const s = get();
      const cur = s.runLog;
      const total = cur.length + incoming.length;
      if (total <= RUN_LOG_MAX_LINES) {
        set({ runLog: [...cur, ...incoming] });
      } else {
        const drop = total - RUN_LOG_MAX_LINES;
        const next =
          incoming.length >= RUN_LOG_MAX_LINES
            ? incoming.slice(incoming.length - RUN_LOG_MAX_LINES)
            : [...cur.slice(drop), ...incoming];
        set({ runLog: next, runLogDropped: s.runLogDropped + drop });
      }
    },

    dropResults(indices, modal) {
      const s = get();
      if (!s.results) return;
      const cases = s.results.cases.filter((_, i) => !indices.includes(i));
      const results: Results = { ...s.results, cases };
      if (modal) delete results.modal;
      if (!cases.length && !results.modal) {
        set({ results: null, resultsRun: s.resultsRun + 1, acceptance: null, acceptanceSig: null, acceptanceError: null, loadedCases: [], loadedModes: [], display: { ...s.display, mode: "model" } });
        return;
      }
      const shift = (i: number) => i - indices.filter((j) => j < i).length;
      const key = (c: Results["cases"][number]) => (c.step !== undefined ? `${c.id}|${c.step}` : c.id);
      const caseId = cases.some((c) => key(c) === s.display.caseId) ? s.display.caseId : cases[0] ? key(cases[0]) : null;
      set({
        results,
        resultsRun: s.resultsRun + 1,
        acceptance: null,
        acceptanceSig: null,
        acceptanceError: null,
        loadedCases: s.loadedCases.filter((i) => !indices.includes(i)).map(shift),
        ...(modal ? { loadedModes: [] } : {}),
        display: { ...s.display, caseId, ...(cases.length ? {} : { mode: "model" as const }) },
      });
    },

    putCaseKind(run, index, kind, values) {
      const s = get();
      if (!s.results || s.resultsRun !== run || !s.results.cases[index]) return;
      const cases = [...s.results.cases];
      cases[index] = withKind(cases[index], kind, values);
      const loaded = [...s.loadedCases.filter((i) => i !== index), index];
      while (loaded.length > LOADED_CASES) {
        const old = loaded.shift()!;
        const c = cases[old];
        cases[old] = pendingCase(headOf(c));
      }
      set({ results: { ...s.results, cases }, loadedCases: loaded });
    },

    dropDerivedKinds() {
      const s = get();
      if (!s.results) return;
      const cases = s.results.cases.map((c) => {
        if (c.pending) return c;
        const p = pendingCase(headOf(c));
        return c.kinds?.includes("primary") || !c.kinds
          ? withKind(p, "primary", {
              displacements: c.displacements,
              reactions: c.reactions,
              ...(c.cracked ? { cracked: c.cracked } : {}),
              ...(c.cracked_beams ? { cracked_beams: c.cracked_beams } : {}),
              ...(c.link_deformations ? { link_deformations: c.link_deformations } : {}),
              ...(c.soil_pressures ? { soil_pressures: c.soil_pressures } : {}),
              ...(c.components ? { components: c.components } : {}),
              ...(c.fiber_walls ? { fiber_walls: c.fiber_walls } : {}),
            })
          : p;
      });
      set({ results: { ...s.results, cases }, acceptance: null, acceptanceSig: null, acceptanceError: null });
    },

    setAcceptance(run, sig, acc) {
      const s = get();
      if (!s.results || s.resultsRun !== run) return;
      set({ acceptance: acc, acceptanceSig: acc ? sig : null, acceptanceError: null });
    },

    setAcceptanceError(run, error) {
      const s = get();
      if (!s.results || s.resultsRun !== run) return;
      set({ acceptanceError: error });
    },

    putModeShape(run, index, shape, other) {
      const s = get();
      const r = s.results;
      const target = other === undefined ? r?.modal : r?.other_modal?.[other];
      if (!r || !target || s.resultsRun !== run || !target.modes[index]) return;
      // Each modal case's modes as they will be; a shape let go is pending again.
      const first = r.modal ? [...r.modal.modes] : [];
      const others = (r.other_modal ?? []).map((mr) => [...mr.modes]);
      const modesOf = (k: number | undefined) => (k === undefined ? first : others[k]);
      const keyOf = (k: number | undefined, i: number) => (k === undefined ? i : `${k}:${i}`);
      modesOf(other)[index] = { ...modesOf(other)[index], shape, pending: false };
      const key = keyOf(other, index);
      const loaded = [...s.loadedModes.filter((x) => x !== key), key];
      while (loaded.length > LOADED_MODES) {
        const old = loaded.shift()!;
        const [k, i] = typeof old === "number" ? [undefined, old] : old.split(":").map(Number);
        const list = modesOf(k);
        if (list?.[i]) list[i] = { ...list[i], shape: [], pending: true };
      }
      set({
        results: {
          ...r,
          ...(r.modal ? { modal: { ...r.modal, modes: first } } : {}),
          ...(r.other_modal ? { other_modal: r.other_modal.map((mr, k) => ({ ...mr, modes: others[k] })) } : {}),
        },
        loadedModes: loaded,
      });
    },

    setResults(results) {
      const s = get();
      const key = (c: Results["cases"][number]) => (c.step !== undefined ? `${c.id}|${c.step}` : c.id);
      const caseId = results && !results.cases.some((c) => key(c) === s.display.caseId) ? (results.cases[0] ? key(results.cases[0]) : null) : s.display.caseId;
      set({ results, resultsRun: s.resultsRun + 1, acceptance: null, acceptanceSig: null, acceptanceError: null, loadedCases: [], loadedModes: [], messages: results?.notes ?? [], display: { ...s.display, caseId } });
    },

    putBucklingShape(run, k, i, shape) {
      const s = get();
      const b = s.results?.buckling?.[k];
      if (!s.results || s.resultsRun !== run || !b?.modes[i]) return;
      const buckling = s.results.buckling!.map((x, j) => (j === k ? { ...x, modes: x.modes.map((m, n) => (n === i ? { ...m, shape, pending: false } : m)) } : x));
      set({ results: { ...s.results, buckling } });
    },

    putStepView(run, id, number, shape) {
      const s = get();
      if (!s.results || s.resultsRun !== run) return;
      const head = s.results.cases.find((c) => c.id === id && c.steps);
      if (!head) return;
      const cases = s.results.cases.filter((c) => !c.transient);
      const step: CaseResult = {
        id,
        step: number,
        saved: { step: { snapshot: false } },
        ...(head.steps ? { steps: head.steps } : {}),
        displacements: shape,
        reactions: [],
        frames: [],
        links: [],
        has_frames: false,
        has_links: false,
        kinds: ["primary"],
        transient: true,
      };
      set({ results: { ...s.results, cases: [...cases, step] }, display: { ...s.display, caseId: `${id}|${number}` } });
    },

    setMeshView(meshView) {
      set({ meshView });
    },

    setRunning(running) {
      set({ running });
    },
});
