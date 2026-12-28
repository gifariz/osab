// Everything the UI needs from outside the browser: the solver, files, dialogs, the window.
// In the desktop app this goes through Tauri commands. In a normal browser (the web demo, and
// `npm run dev:web` for development and the click tests) the same solver runs as WebAssembly in a
// background thread (solver.worker.ts).

import { fileUnits } from "../model/fileUnits";
import type { AppliedFiberWall, GeneratedHingesReply } from "../model/hingeLibrary";
import { t } from "../i18n";
import { errorText } from "../i18n/editError";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open, save } from "@tauri-apps/plugin-dialog";

import { normalizeModel } from "../model/ops";
import { withFileFormat } from "../model/io/normalize";
import type { AcceptanceResults, CaseResult, Histories, Id, StepTable, TimeFunction, Material, MeshInfo, Model, ModeShape, ResultKind, Results, SolverError, SpectrumFunction, StiffZone } from "../model/types";
import type { ShapeSpec } from "../model/sectionShapes";
import { BrowserSolver } from "./browserSolver";
import type { WorkerCommand } from "./solver.worker";
import { decodeKind, decodeShape, fromSummary, type ResultsSummary } from "./resultCases";

/**
 * The browser's size limit: analysis joints (object joints + mesh joints) per run; about 12 s for a meshed
 * slab in Chrome on the development PC (2026-10-23: 2,601 joints 1.6 s, 5,041 4.4 s, 7,396 10 s, 10,201
 * 17 s). The desktop app has none.
 */
export const BROWSER_MAX_JOINTS = 8000;

/**
 * Largest model file the browser opens, in MB: large models open and can be edited and saved (only a run
 * has the joint limit above); this stops wrong files.
 */
export const BROWSER_MAX_FILE_MB = 200;

export interface Oriented {
  model: Model;
  reversed: string[];
}

/** The memory an analysis needs before the run, in GB (`free` unknown in a browser). */
export interface MemoryEstimate {
  equations: number;
  needed: number;
  factor: number;
  free: number | null;
  fits: boolean;
  /** How the run would save memory (the solver's words), if it must. */
  note?: string;
}

/** The analysis mesh only (View > Show Analysis Mesh before a run), with the mesh step's notes. */
export interface MeshView {
  notes: string[];
  mesh: MeshInfo;
}

export interface OpenedFile {
  path: string | null;
  name: string;
  model: Model;
  /** Results saved with the model (desktop: `<name>.results.json`, when they belong to it). */
  results?: Results;
}

/** The converter's report (`convert/src/report.rs`): what was read or written, and what was not. */
export interface ConvertReport {
  source: { format: string; program: string; version: string; units: string[] };
  warnings?: { rule: string; what: string; effect: string; count: number }[];
  unknown?: { line: number; what: string; section: string; keyword: string; key: string; value: string; effect: string; count: number }[];
  not_converted?: { rule: string; what: string; effect: string; count: number; objects?: string[]; cases?: string[]; combos?: string[] }[];
  ignored?: { rule: string; reason: string; count: number }[];
  converted?: Record<string, number>;
  checks?: { name: string; source: number; osab: number; verdict: string }[];
  not_written?: { what: string; reason: string; count: number; words?: string }[];
  relabelled?: string[];
  notes?: string[];
}

/** A text model read by the converter (File > Import): the model, its report and the file's name. */
export interface ImportedFile {
  name: string;
  model: Model;
  report: ConvertReport;
}

/** The text formats the converter writes. */
export type TextFormat = "etabs" | "safe";

/** A model written as a text model, with the converter's report. */
export interface ExportedText {
  text: string;
  report: ConvertReport;
}

/** A section shape's numbers (solver: `osab_mesh::section::SectionProps`) and its outline to draw. */
export interface ShapeProps {
  A: number;
  I22: number;
  I33: number;
  I23: number;
  J: number;
  As2: number;
  As3: number;
  depth: number;
  width: number;
  centroid_offset: [number, number];
  self_weight?: number;
  outline: [number, number][][];
  /** A list section's plain shape (its dimensions in the model's unit), kept for drawing it. */
  like?: ShapeSpec;
  fill_outline?: [number, number][][];
}

/** A spectrum function's points (period, value) and, for ASCE 7-16 and KDS 41 17 00, Fa, Fv, SDS and SD1. */
/** The record spectrum's input: one function or a pair (with their values), the pair's rule, the damping, the periods. */
export interface RecordSpectrumInput {
  functions: TimeFunction[];
  rule?: "maximum-direction" | "srss";
  damping?: number;
  periods: number[];
}

export interface RecordSpectrum {
  periods: number[];
  displacement: number[];
  pseudo_acceleration: number[];
}

export interface SpectrumPoints {
  points: [number, number][];
  asce7_16?: { fa: number; fv: number; sds: number; sd1: number };
  kds41_17_00?: { fa: number; fv: number; sds: number; sd1: number };
}

export interface AnalyzeOptions {
  /** Resume a matching stopped case from its restart point in the results folder (default true on desktop). */
  resume?: boolean;
  /** Write a restart point at most every N minutes of run time (null/undefined: off). */
  restartEveryMinutes?: number | null;
}

export interface Backend {
  readonly kind: "desktop" | "browser";
  /** Runs the analysis: the results come with every case pending (`ipc/resultCases.ts`). */
  /** `force`: run even when the analysis is estimated not to fit in memory (desktop only). */
  /** Runs the model; `path`, the model file (the desktop app reads its record files from beside it). */
  /** `onLog`: each line of the run log: the desktop app hands them on while
   * the run goes (and writes them beside a saved model, as `<model>.log`), the browser at its end. */
  analyze(model: Model, force?: boolean, path?: string | null, onLog?: (lines: string[]) => void, options?: AnalyzeOptions): Promise<Results>;
  /**
   * A record file picked by the user, as a time function names it: the desktop app gives its path relative to the
   * folder of the model saved at `modelPath` (an error when the model is not saved yet); the browser its name and
   * its text (it has no files beside the model: the values are kept inside).
   */
  pickRecordFile(modelPath: string | null): Promise<{ file: string; text?: string } | null>;
  /** A time function as the run reads it: its record file from beside the model saved at `modelPath`, else its copy; with the reading's notes. */
  readRecord(modelPath: string | null, f: TimeFunction): Promise<{ function: TimeFunction; notes: string[] }>;
  /** A kind of the values of a case of the last run (or of the results opened with the model), by its index. */
  resultKind(index: number, kind: ResultKind): Promise<Partial<CaseResult>>;
  /**
   * Gets a kind of many cases ready (tables over all cases), reporting progress (`done` of `total`); resolves with
   * the indices that are ready, to read with `resultKind`. `stopResults` stops it, keeping what is done.
   */
  makeResults(indices: number[], kind: ResultKind, progress?: (done: number, total: number) => void): Promise<number[]>;
  stopResults(): Promise<void>;
  /** Keep the kinds worked out after the run with the results (on), or in memory only. */
  resultsSettings(storeDerived: boolean): Promise<void>;
  /** Deletes the kinds worked out after the run (primary results kept). */
  deleteDerived(): Promise<void>;
  /** Evaluates acceptance ratios on the run's results using the engine (never computed in TypeScript). */
  acceptance(model: Model): Promise<AcceptanceResults>;
  /** The shape of a mode of the last run's modal case, by its index in the modes. */
  /** A mode's shape (its index in that case's modes) of the first modal case, or of the `other`-th one after it. */
  modeShape(index: number, other?: number): Promise<ModeShape>;
  /** The step table of the case with steps whose result is at `index` (either of its results); an error for a case without steps. */
  stepTable(index: number): Promise<StepTable>;
  /**
   * The displacements of saved step `number` of the case with steps whose result is at `index` (the time slider; a
   * history case's step without kept values is made from its modes). The desktop app only: null in the browser.
   */
  stepDisplacements(index: number, number: number): Promise<ModeShape | null>;
  /** A buckling mode's shape (`mode` from 0) of the `case`-th buckling case (the desktop app sends shapes when shown; the browser has them all). */
  bucklingShape(caseIndex: number, mode: number): Promise<ModeShape>;
  /** The histories of the case with steps whose result is at `index`: the columns of `monitors` (all when absent), in that order. */
  histories(index: number, monitors?: string[]): Promise<Histories>;
  /** Deletes the results of the cases at `indices` (and with `modal` the modal results); the rest close up. */
  deleteResults(indices: number[], modal: boolean): Promise<void>;
  mesh(model: Model): Promise<MeshView>;
  /** The memory an analysis of the model needs (GB), before a run. */
  estimate(model: Model): Promise<MemoryEstimate>;
  /** The automatic stiff zones the analysis adds (empty when no section asks for them). */
  stiffZones(model: Model): Promise<StiffZone[]>;
  orient(model: Model): Promise<Oriented>;
  /** A spectrum function's points as an analysis uses them (and ASCE 7-16's coefficients); an error says what is wrong. */
  spectrum(f: SpectrumFunction): Promise<SpectrumPoints>;
  /** A section shape's properties and outline as the analysis uses them (lengths in `length`, the model's unit); an error says what is wrong. */
  section(shape: ShapeSpec, materials: Material[], length?: string): Promise<ShapeProps>;
  /** A record's response spectrum (one time function or a pair, with values): per period the displacement and the pseudo-acceleration, in the functions' units. */
  recordSpectrum(input: RecordSpectrumInput): Promise<RecordSpectrum>;
  /** The steel section list: [name, type] of every shape. */
  sectionList(): Promise<[string, string][]>;
  /** Generated hinge entries from `hinge_rules` and any per-hinge solver refusals. */
  generatedHinges(model: Model): Promise<GeneratedHingesReply>;
  /** Per-object applied fiber-wall layout for one area and hinge property/rule. */
  appliedWallHinge(model: Model, area: Id, property: Id): Promise<AppliedFiberWall>;
  /** Whether a running analysis can be stopped (the browser's solver runs in a worker). */
  readonly canStop: boolean;
  /** Stops the running analysis; it ends with an error of kind "stopped". */
  stop(): void;
  /** Opens a help document bundled with the app (`page`: its start page from the app's root): a window of its own in the desktop app, a new tab in the browser. */
  openDocument(page: string, title: string): Promise<void>;
  /**
   * Opens a model: the file at `path`, or one picked in a dialog. With its results the desktop app keeps those from here
   * on; without (`withResults` false: another file is only read) the results kept stay those of the model on screen.
   */
  openModel(path?: string, withResults?: boolean): Promise<OpenedFile | null>;
  /** A model without saved results is on screen now: the results kept go, and a run still going brings none. */
  leaveResults(): Promise<void>;
  /** Reads a text model picked in a dialog (File > Import); null when cancelled. */
  importModel(): Promise<ImportedFile | null>;
  /** Writes the model as a text model (File > Export); `stories` for the slab format (none: all). */
  exportModel(model: Model, format: TextFormat, stories: string[]): Promise<ExportedText>;
  /** The model file the app was started with (a double-clicked `.osab` file), if any. */
  startupFile(): Promise<string | null>;
  /**
   * Saves to `path`, or asks for a file name when it is null. Returns null when cancelled. With
   * `withResults` (the results shown belong to this model) the desktop app saves them next to it; `resultsNotSaved`:
   * why it could not, the model itself being saved.
   */
  saveModel(model: Model, path: string | null, suggestedName: string, withResults?: boolean): Promise<{ path: string | null; name: string; resultsNotSaved?: SolverError } | null>;
  /**
   * Saves bytes the window made (a table export) as a file: the desktop app asks where (`filter`: the file
   * type), the browser downloads it. Returns where it was saved (the desktop app: the whole path, folder and name;
   * the browser: the name, in its downloads), or null when cancelled.
   */
  saveFile(suggestedName: string, data: Uint8Array, filter: { name: string; extensions: string[] }): Promise<string | null>;
  confirm(message: string, title: string): Promise<boolean>;
  setTitle(title: string): void;
  /** Window frame colours (title bar); null follows Windows. */
  setTheme(theme: "light" | "dark" | null): void;
  /** Asks before closing the window when there are unsaved changes. */
  onCloseRequested(isDirty: () => boolean, askDiscard: () => Promise<boolean>): void;
}

/** A failed solver or file call; `report` says what went wrong (and which joint, if known). */
export class BackendError extends Error {
  constructor(public report: SolverError) {
    super(report.message);
  }
}

const toError = (e: unknown): BackendError => {
  if (e instanceof BackendError) return e;
  if (e && typeof e === "object" && "message" in e && "kind" in e) {
    const report = e as SolverError;
    // Said in the window's language wherever it is shown.
    return new BackendError(report.kind === "results_replaced" ? { ...report, message: t("msg.resultsReplaced") } : report);
  }
  if (e instanceof Error) return new BackendError({ kind: "unknown", message: errorText(e) });
  return new BackendError({ kind: "unknown", message: String(e) });
};

const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;
// Models are saved as `.osab` (JSON inside); `.json` files still open.
const openFilters = () => [{ name: t("msg.fileFilter"), extensions: ["osab", "json"] }];
const saveFilters = () => [{ name: t("msg.fileFilter"), extensions: ["osab"] }];
/** The text models File > Import reads and File > Export writes. */
export const textFilter = (format: TextFormat) => (format === "etabs" ? { name: t("file.e2k"), extensions: ["e2k"] } : { name: t("file.f2k"), extensions: ["f2k"] });
const importFilters = () => [textFilter("etabs"), textFilter("safe")];
/** The name a model is saved under: `.osab`, also for a model opened from a `.json` file. */
export const osabName = (name: string) => (/\.(json|osab)$/i.test(name) ? name.replace(/\.json$/i, ".osab") : `${name}.osab`);

class DesktopBackend implements Backend {
  readonly kind = "desktop" as const;
  readonly canStop = true;
  /** The summary of the results kept in the Rust process (for reading their cases' numbers). */
  private summary: ResultsSummary | null = null;
  /** Goes up when a run begins and when another model comes on screen: a run that ends later than that keeps nothing. */
  private turn = 0;
  /** The last `leaveResults`, on its way: what fills the kept results again waits for it. */
  private leaving: Promise<unknown> = Promise.resolve();

  /** Asks for values of the results kept; an error when they are others by the time the answer comes. */
  private async ask<T>(command: string, args: Record<string, unknown>): Promise<{ values: T; summary: ResultsSummary }> {
    const summary = this.summary;
    const values = await invoke<T>(command, args);
    if (!summary || summary !== this.summary) throw new BackendError({ kind: "no_results", message: "these results are not kept any more" });
    return { values, summary };
  }

  private keep(s: ResultsSummary): Results {
    this.summary = s;
    return fromSummary(s);
  }

  stop() {
    void invoke("stop_analysis").catch(() => {});
  }

  /** Where the run log's lines go: the last run's `onLog`. Incoming events are coalesced per frame so
   * 100,000+ progress lines do not trigger 100,000 store updates. */
  private onLog: ((lines: string[]) => void) | null = null;
  private pendingLog: string[] = [];
  private logFlushTimer: number | null = null;
  private logListener: Promise<unknown> | null = null;

  private flushLog() {
    if (this.logFlushTimer !== null) {
      clearTimeout(this.logFlushTimer);
      this.logFlushTimer = null;
    }
    if (this.pendingLog.length && this.onLog) {
      const batch = this.pendingLog;
      this.pendingLog = [];
      this.onLog(batch);
    }
  }

  async analyze(model: Model, force = false, path: string | null = null, onLog?: (lines: string[]) => void, options?: AnalyzeOptions): Promise<Results> {
    this.flushLog();
    this.pendingLog = [];
    this.onLog = onLog ?? null;
    this.logListener ??= import("@tauri-apps/api/event").then(({ listen }) =>
      listen<string>("run-log", (e) => {
        if (!this.onLog) return;
        this.pendingLog.push(e.payload);
        if (this.logFlushTimer === null) {
          this.logFlushTimer = setTimeout(() => this.flushLog(), 32) as unknown as number;
        }
      }),
    );
    await this.logListener;
    await this.leaving;
    const turn = ++this.turn;
    try {
      const s = await invoke<ResultsSummary>("analyze", {
        model: withFileFormat(model),
        force,
        path,
        resume: options?.resume ?? true,
        restartEveryMinutes: options?.restartEveryMinutes ?? null,
      });
      return turn === this.turn ? this.keep(s) : fromSummary(s);
    } catch (e) {
      throw toError(e);
    } finally {
      this.flushLog();
    }
  }

  async pickRecordFile(modelPath: string | null): Promise<{ file: string } | null> {
    if (!modelPath) throw new BackendError({ kind: "io", message: t("rec.saveFirst") });
    const path = await open({ multiple: false, directory: false });
    if (typeof path !== "string") return null;
    return { file: await invoke<string>("record_path", { modelPath, file: path }) };
  }

  async readRecord(modelPath: string | null, f: TimeFunction) {
    try {
      return await invoke<{ function: TimeFunction; notes: string[] }>("record_function", { modelPath, function: f });
    } catch (e) {
      throw toError(e);
    }
  }

  async resultKind(index: number, kind: ResultKind): Promise<Partial<CaseResult>> {
    try {
      const { values, summary } = await this.ask<ArrayBuffer>("result_kind", { index, kind });
      if (!summary.cases[index]) throw new BackendError({ kind: "no_results", message: "no results for this case" });
      return decodeKind(values, kind, summary.geometry);
    } catch (e) {
      throw toError(e);
    }
  }

  async makeResults(indices: number[], kind: ResultKind, progress?: (done: number, total: number) => void): Promise<number[]> {
    const { listen } = await import("@tauri-apps/api/event");
    const off = progress ? await listen<{ kind: string; done: number; total: number }>("results-progress", (e) => e.payload.kind === kind && progress(e.payload.done, e.payload.total)) : null;
    try {
      return await invoke<number[]>("make_results", { indices, kind });
    } catch (e) {
      throw toError(e);
    } finally {
      off?.();
    }
  }

  async stopResults() {
    await invoke("stop_results").catch(() => undefined);
  }

  async resultsSettings(storeDerived: boolean) {
    await invoke("results_settings", { storeDerived }).catch(() => undefined);
  }

  async deleteDerived() {
    try {
      await invoke("delete_derived");
    } catch (e) {
      throw toError(e);
    }
  }

  async acceptance(model: Model): Promise<AcceptanceResults> {
    try {
      return (await this.ask<AcceptanceResults>("result_acceptance", { model })).values;
    } catch (e) {
      throw toError(e);
    }
  }

  async modeShape(index: number, other?: number): Promise<ModeShape> {
    try {
      const { values, summary } = await (other === undefined ? this.ask<ArrayBuffer>("result_mode", { index }) : this.ask<ArrayBuffer>("result_other_mode", { case: other, index }));
      return decodeShape(values, (other === undefined ? summary.modal : summary.other_modal?.[other])?.joints);
    } catch (e) {
      throw toError(e);
    }
  }

  async stepTable(index: number): Promise<StepTable> {
    try {
      return (await this.ask<StepTable>("result_steps", { index })).values;
    } catch (e) {
      throw toError(e);
    }
  }

  async bucklingShape(caseIndex: number, mode: number): Promise<ModeShape> {
    try {
      const { values, summary } = await this.ask<ArrayBuffer>("result_buckling_shape", { case: caseIndex, mode });
      return decodeShape(values, summary.buckling?.[caseIndex]?.joints);
    } catch (e) {
      throw toError(e);
    }
  }

  async stepDisplacements(index: number, number: number): Promise<ModeShape | null> {
    try {
      const { values, summary } = await this.ask<ArrayBuffer>("result_step_displacements", { index, number });
      return decodeShape(values, summary.geometry?.displacements);
    } catch (e) {
      throw toError(e);
    }
  }

  async histories(index: number, monitors?: string[]): Promise<Histories> {
    try {
      return (await this.ask<Histories>("result_histories", { index, monitors: monitors ?? null })).values;
    } catch (e) {
      throw toError(e);
    }
  }

  async deleteResults(indices: number[], modal: boolean) {
    try {
      await invoke("delete_results", { indices, modal });
    } catch (e) {
      throw toError(e);
    }
    const s = this.summary;
    if (s) this.summary = { ...s, cases: s.cases.filter((_, i) => !indices.includes(i)), ...(modal ? { modal: undefined } : {}) };
  }

  async mesh(model: Model): Promise<MeshView> {
    try {
      return await invoke<MeshView>("mesh_model", { model: withFileFormat(model) });
    } catch (e) {
      throw toError(e);
    }
  }

  async estimate(model: Model): Promise<MemoryEstimate> {
    try {
      return await invoke<MemoryEstimate>("estimate_memory", { model: withFileFormat(model) });
    } catch (e) {
      throw toError(e);
    }
  }

  async stiffZones(model: Model): Promise<StiffZone[]> {
    try {
      return await invoke<StiffZone[]>("stiff_zones", { model });
    } catch (e) {
      throw toError(e);
    }
  }

  async orient(model: Model): Promise<Oriented> {
    try {
      const o = await invoke<Oriented>("orient_model", { model });
      return { model: normalizeModel(o.model), reversed: o.reversed };
    } catch (e) {
      throw toError(e);
    }
  }

  async section(shape: ShapeSpec, materials: Material[], length?: string): Promise<ShapeProps> {
    try {
      return await invoke<ShapeProps>("section_shape", { input: { shape, materials, length } });
    } catch (e) {
      throw toError(e);
    }
  }

  async sectionList(): Promise<[string, string][]> {
    return await invoke<[string, string][]>("section_list");
  }

  async generatedHinges(model: Model): Promise<GeneratedHingesReply> {
    try {
      return await invoke<GeneratedHingesReply>("generated_hinges", { model });
    } catch (e) {
      throw toError(e);
    }
  }

  async appliedWallHinge(model: Model, area: Id, property: Id): Promise<AppliedFiberWall> {
    try {
      return await invoke<AppliedFiberWall>("applied_wall_hinge", { model, area, property });
    } catch (e) {
      throw toError(e);
    }
  }

  async openDocument(page: string, title: string) {
    try {
      await invoke("open_document", { page, title });
    } catch (e) {
      throw toError(e);
    }
  }

  async recordSpectrum(input: RecordSpectrumInput): Promise<RecordSpectrum> {
    try {
      return await invoke<RecordSpectrum>("record_spectrum", { input });
    } catch (e) {
      throw toError(e);
    }
  }

  async spectrum(f: SpectrumFunction): Promise<SpectrumPoints> {
    try {
      return await invoke<SpectrumPoints>("spectrum_function", { function: f });
    } catch (e) {
      throw toError(e);
    }
  }

  async startupFile(): Promise<string | null> {
    return await invoke<string | null>("startup_file");
  }

  async openModel(given?: string, withResults = true): Promise<OpenedFile | null> {
    const path = given ?? (await open({ multiple: false, directory: false, filters: openFilters() }));
    if (typeof path !== "string") return null;
    const before = this.summary;
    try {
      const raw = await invoke<unknown>("open_model", { path });
      const file = { path, name: baseName(path), model: normalizeModel(raw) };
      if (!withResults) return file;
      // Results saved with a file in other units are in those units: not shown (run again).
      const converted = fileUnits(raw).force !== "kN" || fileUnits(raw).length !== "m";
      // Last, when the file is sure to come on screen: from here on the results kept are its own.
      await this.leaving;
      this.summary = null;
      const saved = await invoke<ResultsSummary | null>("open_results", { path });
      this.turn++;
      return { ...file, ...(saved && !converted ? { results: this.keep(saved) } : {}) };
    } catch (e) {
      // Not opened: the model on screen stays, with its results.
      this.summary ??= before;
      throw toError(e);
    }
  }

  async leaveResults() {
    this.turn++;
    this.summary = null;
    this.leaving = invoke("leave_results").catch(() => undefined);
    await this.leaving;
  }

  async importModel(): Promise<ImportedFile | null> {
    const path = await open({ multiple: false, directory: false, filters: importFilters() });
    if (typeof path !== "string") return null;
    try {
      const r = await invoke<{ model: unknown; report: ConvertReport }>("import_text_model", { path });
      return { name: baseName(path), model: normalizeModel(r.model), report: r.report };
    } catch (e) {
      throw toError(e);
    }
  }

  async exportModel(model: Model, format: TextFormat, stories: string[]): Promise<ExportedText> {
    try {
      return await invoke<ExportedText>("export_text_model", { request: { model: withFileFormat(model), format, stories } });
    } catch (e) {
      throw toError(e);
    }
  }

  async saveModel(model: Model, path: string | null, suggestedName: string, withResults = false) {
    const target = path ?? (await save({ filters: saveFilters(), defaultPath: osabName(suggestedName) }));
    if (!target) return null;
    try {
      await invoke("save_model", { path: target, model: withFileFormat(model), withResults });
    } catch (e) {
      const error = toError(e);
      if (!["results_held", "results_not_saved", "results_replaced"].includes(error.report.kind)) throw error;
      return { path: target, name: baseName(target), resultsNotSaved: error.report };
    }
    return { path: target, name: baseName(target) };
  }

  async saveFile(suggestedName: string, data: Uint8Array, filter: { name: string; extensions: string[] }) {
    const target = await save({ filters: [filter], defaultPath: suggestedName });
    if (!target) return null;
    try {
      await invoke("write_file", data, { headers: { path: encodeURIComponent(target) } });
    } catch (e) {
      throw toError(e);
    }
    // The whole path: "Written to ..." says which folder too.
    return target;
  }

  confirm(message: string, title: string) {
    return ask(message, { title, kind: "warning" });
  }

  setTitle(title: string) {
    void getCurrentWindow().setTitle(title);
    document.title = title;
  }

  setTheme(theme: "light" | "dark" | null) {
    void getCurrentWindow().setTheme(theme);
  }

  onCloseRequested(isDirty: () => boolean, askDiscard: () => Promise<boolean>) {
    const win = getCurrentWindow();
    void win.onCloseRequested(async (event) => {
      if (!isDirty()) return;
      event.preventDefault();
      if (await askDiscard()) await win.destroy();
    });
  }
}

/** The browser's own errors in the UI language (the solver's other messages are shown as they come). */
export function browserError(e: SolverError): SolverError {
  if (e.kind === "too_big") return { ...e, message: t("msg.tooBig", { joints: e.joints ?? "?", limit: e.limit ?? "?" }) };
  if (e.kind === "stopped") return { ...e, message: t("msg.runStopped") };
  if (e.kind === "crash") return { ...e, message: e.message ? t("msg.solverCrashed", { error: e.message }) : t("msg.solverOutOfMemory") };
  if (e.kind === "load") return { ...e, message: t("msg.solverLoad", { error: e.message }) };
  return e;
}

class BrowserBackend implements Backend {
  async startupFile(): Promise<string | null> {
    return null;
  }

  readonly kind = "browser" as const;
  readonly canStop = true;
  private solver = new BrowserSolver(() => new Worker(new URL("./solver.worker.ts", import.meta.url), { type: "module" }));

  private async call<T>(command: WorkerCommand, model: unknown): Promise<T> {
    const reply = await this.solver.call<T>(command, model, BROWSER_MAX_JOINTS);
    if (reply.error) throw new BackendError(browserError(reply.error));
    return reply.ok as T;
  }

  stop() {
    this.solver.stop();
  }

  async analyze(model: Model, _force?: boolean, _path?: string | null, onLog?: (lines: string[]) => void, _options?: AnalyzeOptions) {
    try {
      return fromSummary(await this.call<ResultsSummary>("analyze", withFileFormat(model)));
    } finally {
      // The module runs in one call: its log comes at the end (a stopped or crashed run leaves none).
      if (onLog) {
        const text = await this.call<string>("run_log", null).catch(() => "");
        if (text) onLog(text.replace(/\n$/, "").split("\n"));
      }
    }
  }

  pickRecordFile(): Promise<{ file: string; text: string } | null> {
    return new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.onchange = async () => {
        const file = input.files?.[0];
        if (!file) return resolve(null);
        if (file.size > BROWSER_MAX_FILE_MB * 1e6) {
          const mb = (file.size / 1e6).toFixed(1);
          return reject(new BackendError({ kind: "io", message: t("msg.fileTooBig", { name: file.name, mb, max: BROWSER_MAX_FILE_MB }) }));
        }
        resolve({ file: file.name, text: await file.text() });
      };
      input.click();
    });
  }

  // The browser has no files beside the model: a function runs on its copy inside.
  async readRecord(_modelPath: string | null, f: TimeFunction) {
    return { function: f, notes: [] };
  }

  resultKind(index: number, kind: ResultKind) {
    return this.call<Partial<CaseResult>>("kind", { index, kind });
  }

  // The browser keeps whole cases in its solver thread: every kind is ready at once.
  async makeResults(indices: number[], _kind: ResultKind, progress?: (done: number, total: number) => void) {
    progress?.(indices.length, indices.length);
    return indices;
  }

  async stopResults() {}

  async resultsSettings() {}

  async deleteDerived() {}

  acceptance(model: Model): Promise<AcceptanceResults> {
    return this.call<AcceptanceResults>("acceptance", model);
  }

  modeShape(index: number, other?: number) {
    return this.call<ModeShape>("mode", other === undefined ? index : { index, other });
  }

  stepTable(index: number) {
    return this.call<StepTable>("steps", { index });
  }

  histories(index: number, monitors?: string[]) {
    return this.call<Histories>("histories", { index, monitors });
  }

  // The browser's summary has every buckling shape.
  async bucklingShape(): Promise<ModeShape> {
    throw new BackendError({ kind: "no_results", message: "no shape for this buckling mode" });
  }

  // The browser keeps no modal coordinates per step: its slider goes over the kept steps only.
  async stepDisplacements() {
    return null;
  }

  async deleteResults(indices: number[], modal: boolean) {
    await this.call("delete", { indices, modal });
  }

  mesh(model: Model) {
    return this.call<MeshView>("mesh", withFileFormat(model));
  }

  estimate(model: Model) {
    return this.call<MemoryEstimate>("estimate", withFileFormat(model));
  }

  stiffZones(model: Model) {
    return this.call<StiffZone[]>("stiff_zones", model);
  }

  async orient(model: Model) {
    const o = await this.call<Oriented>("orient", model);
    return { model: normalizeModel(o.model), reversed: o.reversed };
  }

  section(shape: ShapeSpec, materials: Material[], length?: string) {
    return this.call<ShapeProps>("section", { shape, materials, length });
  }

  sectionList() {
    return this.call<[string, string][]>("section_list", {});
  }

  generatedHinges(model: Model) {
    return this.call<GeneratedHingesReply>("generated_hinges", model);
  }

  appliedWallHinge(model: Model, area: Id, property: Id) {
    return this.call<AppliedFiberWall>("applied_wall_hinge", { model, area, property });
  }

  recordSpectrum(input: RecordSpectrumInput) {
    return this.call<RecordSpectrum>("record_spectrum", input);
  }

  // The documents are files of the site, beside the app (its base path).
  async openDocument(page: string) {
    window.open(new URL(page, document.baseURI).href, "_blank", "noopener");
  }

  spectrum(f: SpectrumFunction) {
    return this.call<SpectrumPoints>("spectrum", f);
  }

  async leaveResults() {
    // Results come only from the run just made here: the app drops those of a run that ends too late.
  }

  openModel(): Promise<OpenedFile | null> {
    return new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".osab,.json,application/json";
      input.onchange = async () => {
        const file = input.files?.[0];
        if (!file) return resolve(null);
        if (file.size > BROWSER_MAX_FILE_MB * 1e6) {
          const mb = (file.size / 1e6).toFixed(1);
          return reject(new BackendError({ kind: "file_too_big", message: t("msg.fileTooBig", { name: file.name, mb, max: BROWSER_MAX_FILE_MB }) }));
        }
        try {
          resolve({ path: null, name: file.name, model: normalizeModel(JSON.parse(await file.text())) });
        } catch (e) {
          reject(new BackendError({ kind: "json", message: t("msg.cannotRead", { name: file.name, error: errorText(e) }) }));
        }
      };
      input.click();
    });
  }

  importModel(): Promise<ImportedFile | null> {
    return new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".e2k,.f2k";
      input.onchange = async () => {
        const file = input.files?.[0];
        if (!file) return resolve(null);
        if (file.size > BROWSER_MAX_FILE_MB * 1e6) {
          const mb = (file.size / 1e6).toFixed(1);
          return reject(new BackendError({ kind: "file_too_big", message: t("msg.fileTooBig", { name: file.name, mb, max: BROWSER_MAX_FILE_MB }) }));
        }
        try {
          // The bytes as they are: the converter works out the file's encoding.
          const r = await this.call<{ model: unknown; report: ConvertReport }>("import", new Uint8Array(await file.arrayBuffer()));
          resolve({ name: file.name, model: normalizeModel(r.model), report: r.report });
        } catch (e) {
          reject(toError(e));
        }
      };
      input.click();
    });
  }

  exportModel(model: Model, format: TextFormat, stories: string[]) {
    return this.call<ExportedText>("export", { model: withFileFormat(model), format, stories });
  }

  async saveModel(model: Model, _path: string | null, suggestedName: string) {
    const blob = new Blob([JSON.stringify(withFileFormat(model), null, 2) + "\n"], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = osabName(suggestedName);
    a.click();
    URL.revokeObjectURL(a.href);
    return { path: null, name: osabName(suggestedName) };
  }

  async saveFile(suggestedName: string, data: Uint8Array) {
    const blob = new Blob([data as BlobPart]);
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = suggestedName;
    a.click();
    URL.revokeObjectURL(a.href);
    return suggestedName;
  }

  async confirm(message: string) {
    return window.confirm(message);
  }

  setTitle(title: string) {
    // The page keeps its own title (index.html): the demo opens an example on load, and search engines
    // would list the page under that model's file name. The window title is kept as data on the page
    // instead (the end-to-end tests read it there).
    document.documentElement.dataset.title = title;
  }

  setTheme() {
    // The browser draws its own frame.
  }

  onCloseRequested(isDirty: () => boolean) {
    // The browser shows its own "leave site?" prompt.
    window.addEventListener("beforeunload", (e) => {
      if (isDirty()) e.preventDefault();
    });
  }
}

export const backend: Backend = isTauri() ? new DesktopBackend() : new BrowserBackend();
