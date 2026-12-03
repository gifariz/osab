import { LOADED_CASES, LOADED_MODES, headOf, pendingCase, withKind } from "../../ipc/resultCases";
import type { CaseResult, MeshInfo, ModeShape, ResultKind, Results } from "../../model/types";
import type { SliceCreator } from "../store";

export interface ResultsSlice {
  results: Results | null;
  /** Goes up with every new set of results (a run, or results opened with the model). */
  resultsRun: number;
  /** Indices of the cases whose values are loaded, most recent last (results on demand). */
  loadedCases: number[];
  /** Indices of the modes whose shapes are loaded, most recent last. */
  loadedModes: number[];
  /** The analysis mesh of the current model (View > Show Analysis Mesh), fetched on demand. */
  meshView: MeshInfo | null;
  running: boolean;
  /** Solver notes from the last run. */
  messages: string[];
  /** Drops the results of the cases at `indices` (and with `modal` the modal results); the rest stay. */
  dropResults(indices: number[], modal: boolean): void;
  setResults(results: Results | null): void;
  /** A case's values, fetched for results on demand; the oldest loaded case beyond a few is dropped again. */
  /** A kind of a case's values, fetched for run `run` (dropped when the results changed since). */
  putCaseKind(run: number, index: number, kind: ResultKind, values: Partial<CaseResult>): void;
  /** The kinds worked out after the run were deleted: every case keeps its primary results only. */
  dropDerivedKinds(): void;
  /** A mode's shape, fetched when a view shows the mode; the oldest loaded shape beyond a few is dropped again. */
  putModeShape(run: number, index: number, shape: ModeShape): void;
  setMeshView(mesh: MeshInfo | null): void;
  setRunning(r: boolean): void;
}

export const createResultsSlice: SliceCreator<ResultsSlice> = (set, get) => ({
    results: null,
    resultsRun: 0,
    loadedCases: [],
    loadedModes: [],
    meshView: null,
    running: false,
    messages: [],

    dropResults(indices, modal) {
      const s = get();
      if (!s.results) return;
      const cases = s.results.cases.filter((_, i) => !indices.includes(i));
      const results: Results = { ...s.results, cases };
      if (modal) delete results.modal;
      if (!cases.length && !results.modal) {
        set({ results: null, resultsRun: s.resultsRun + 1, loadedCases: [], loadedModes: [], display: { ...s.display, mode: "model" } });
        return;
      }
      const shift = (i: number) => i - indices.filter((j) => j < i).length;
      const key = (c: Results["cases"][number]) => (c.step ? `${c.id}|${c.step}` : c.id);
      const caseId = cases.some((c) => key(c) === s.display.caseId) ? s.display.caseId : cases[0] ? key(cases[0]) : null;
      set({
        results,
        resultsRun: s.resultsRun + 1,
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
        return c.kinds?.includes("primary") || !c.kinds ? withKind(p, "primary", { displacements: c.displacements, reactions: c.reactions }) : p;
      });
      set({ results: { ...s.results, cases } });
    },

    putModeShape(run, index, shape) {
      const s = get();
      const modal = s.results?.modal;
      if (!modal || s.resultsRun !== run || !modal.modes[index]) return;
      const modes = [...modal.modes];
      modes[index] = { ...modes[index], shape, pending: false };
      const loaded = [...s.loadedModes.filter((i) => i !== index), index];
      while (loaded.length > LOADED_MODES) {
        const old = loaded.shift()!;
        modes[old] = { ...modes[old], shape: [], pending: true };
      }
      set({ results: { ...s.results!, modal: { ...modal, modes } }, loadedModes: loaded });
    },

    setResults(results) {
      const s = get();
      const key = (c: Results["cases"][number]) => (c.step ? `${c.id}|${c.step}` : c.id);
      const caseId = results && !results.cases.some((c) => key(c) === s.display.caseId) ? (results.cases[0] ? key(results.cases[0]) : null) : s.display.caseId;
      set({ results, resultsRun: s.resultsRun + 1, loadedCases: [], loadedModes: [], messages: results?.notes ?? [], display: { ...s.display, caseId } });
    },

    setMeshView(meshView) {
      set({ meshView });
    },

    setRunning(running) {
      set({ running });
    },
});
