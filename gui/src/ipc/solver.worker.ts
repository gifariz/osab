// The browser's solver in a background thread (Web Worker), so the page stays responsive during a run.
// Loads the WebAssembly module (`osab.wasm`, built by `npm run build:wasm`) on the first call and
// answers one call at a time; after a crash the next call loads a fresh module. A run's results stay
// here: the page gets their summary and asks for a kind of each case it shows ("kind", with the case's index and
// the kind) and, when the summary leaves a mode's shape out, for the shape ("mode", with the mode's index).

import type { EnvelopeKind, ResultKind, Results } from "../model/types";
import { casePart, historiesOf, stepTableOf, summarize } from "./resultCases";
import wasmUrl from "./osab.wasm?url";
import { WasmSolver, type Reply, type SolverCommand } from "./wasm";

/** What the page asks the worker: a solver command, or a part of the last run's results. */
export type WorkerCommand = SolverCommand | "kind" | "mode" | "delete" | "steps" | "histories";

export interface SolverRequest {
  id: number;
  command: WorkerCommand;
  /** The model; for "kind", the case's index and the kind; for "mode", the mode's index; for "delete", the cases' indices and whether the modal results go; for "steps" and "histories", the case's index (and the monitors). */
  model: unknown;
  /** Size limit for `analyze` (analysis joints; 0: none). */
  maxJoints: number;
}

export interface SolverResponse {
  id: number;
  reply: Reply;
}

let module: Promise<WasmSolver> | null = null;

async function load() {
  const res = await fetch(wasmUrl);
  if (!res.ok) throw new Error(`${wasmUrl}: ${res.status} ${res.statusText}`);
  return WasmSolver.load(await res.arrayBuffer());
}

/** The last run's results. */
let last: Results | null = null;

async function answer({ command, model, maxJoints }: SolverRequest): Promise<Reply> {
  if (command === "delete") {
    const { indices, modal } = model as { indices: number[]; modal: boolean };
    if (last) last = { ...last, cases: last.cases.filter((_, i) => !indices.includes(i)), ...(modal ? { modal: undefined } : {}) };
    return { ok: null };
  }
  if (command === "kind") {
    const { index, kind } = model as { index: number; kind: ResultKind };
    const c = last?.cases[index];
    return c ? { ok: casePart(c, kind) } : { error: { kind: "no_results", message: "no results for this case" } };
  }
  if (command === "steps" || command === "histories") {
    // A case with steps: its step table, or its histories (chosen monitors), from the run's `case_steps`.
    const { index, monitors } = model as { index: number; monitors?: string[] };
    try {
      const out = last && (command === "steps" ? stepTableOf(last, index) : historiesOf(last, index, monitors));
      return out ? { ok: out } : { error: { kind: "no_results", message: "this case has no steps" } };
    } catch (e) {
      return { error: { kind: "no_results", message: String(e instanceof Error ? e.message : e) } };
    }
  }
  if (command === "mode") {
    // A mode of the first modal case (its index), or { index, other } of the other-th one after it.
    const which = model as number | { index: number; other: number };
    const m = typeof which === "number" ? last?.modal?.modes[which] : last?.other_modal?.[which.other]?.modes[which.index];
    return m ? { ok: m.shape } : { error: { kind: "no_results", message: "no shape for this mode" } };
  }
  let solver: WasmSolver;
  try {
    solver = await (module ??= load());
  } catch (e) {
    module = null;
    return { error: { kind: "load", message: String(e) } };
  }
  const payload =
    command === "acceptance"
      ? last
        ? {
            model,
            results: {
              cases: last.cases.map(({ id, combination, stopped, step, components, fiber_walls, story_drifts, pier_forces, links, frames }) => ({
                id,
                combination,
                stopped,
                step,
                components,
                fiber_walls,
                story_drifts,
                pier_forces,
                links,
                frames,
              })),
              case_steps: last.case_steps?.map(({ case: c, coordinate, rows }) => ({ case: c, coordinate, rows })),
              notes: last.notes,
            },
          }
        : null
      : model;
  if (command === "acceptance" && !payload) {
    return { error: { kind: "no_results", message: "no results: run the analysis again" } };
  }
  const reply = solver.call(command, payload, maxJoints);
  if (solver.stopped) module = null;
  if (command === "analyze" && reply.ok) {
    const raw = reply.ok as Results;
    const directEnv = new Map<string, EnvelopeKind[]>();
    const hcs = (model as { history_cases?: { id: string; type?: string; output?: { envelopes?: EnvelopeKind[] } }[] })?.history_cases ?? [];
    for (const h of hcs) {
      if (h.type === "direct" && h.output?.envelopes !== undefined) directEnv.set(h.id, h.output.envelopes);
    }
    last = directEnv.size
      ? {
          ...raw,
          cases: raw.cases.map((c) => {
            if (c.combination) return c;
            const isBound = c.step === "max" || c.step === "min" || (c.saved !== undefined && "bound" in c.saved);
            const env = isBound ? directEnv.get(c.id) : undefined;
            return env !== undefined ? { ...c, envelopes: env } : c;
          }),
        }
      : raw;
    return { ok: summarize(last) };
  }
  return reply;
}

self.onmessage = async (e: MessageEvent<SolverRequest>) => {
  const response: SolverResponse = { id: e.data.id, reply: await answer(e.data) };
  postMessage(response);
};
