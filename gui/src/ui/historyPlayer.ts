// The playback of a history case's deformed shape (Display > Deformed, Animate on a history case): one player for
// the window, so every view showing the case draws the same step. A step's values are fetched when the playback
// first needs them (the desktop app makes any saved step from the modes; the browser has the kept steps only) and
// kept within a memory budget. The clock moves through the steps at a speed, once or in a loop; it draws the
// latest step here at or before its time and waits when none is (a large model then plays at the pace its steps
// arrive, never out of order). `drawStep(k)` draws step k on demand, so a later export can go frame by frame.

import { useEffect } from "react";
import { create } from "zustand";

import { backend } from "../ipc/backend";
import { hasKind } from "../ipc/resultCases";
import { advance, contourRanges, envelopePeak, frameAt, packShape, playable, playFrames, stepPeak, stepRanges, type ContourComponent, type PlayFrame } from "../model/historyPlayback";
import type { Id, ModeShape, Results, StepRow, StepTable } from "../model/types";
import { caseOf } from "../scene/buildResultsScene";
import { useStore } from "../state/store";
import { isSnapshot, stepTableFor } from "./stepTables";

/** Memory kept for steps' values: a step of a model with J joints takes 24·J bytes (at least a few steps are kept). */
const BUDGET = 256 * 1024 * 1024;
/** Steps fetched ahead of the clock at most at once. */
const AHEAD = 3;

export interface PlayerState {
  /** The run and case played (`run|id`; null: none). */
  key: string | null;
  /** loading: the case's steps, scale and first step are being fetched; none: it has no step to play. */
  status: "idle" | "loading" | "ready" | "none";
  frames: PlayFrame[];
  /** Only the kept steps play (the browser: the others cannot be made). */
  keptOnly: boolean;
  /** The joints of a step's values, in their order. */
  joints: Id[];
  /** The largest displacement over the history: its one scale. */
  peak: number;
  /** Each area contour's colour range over the whole history (from its Max and Min): fixed while it plays. */
  ranges: Record<ContourComponent, { min: number; max: number }> | null;
  /** The step drawn (in `frames`) and its values. */
  index: number;
  shape: Float32Array | null;
  playing: boolean;
  /** Times real time. */
  speed: number;
  loop: boolean;
  /** The clock waits for a step's values. */
  waiting: boolean;
}

const idle = { key: null, status: "idle" as const, frames: [], keptOnly: false, joints: [], peak: 0, ranges: null, index: 0, shape: null, playing: false, waiting: false };

export const usePlayer = create<PlayerState>(() => ({ ...idle, speed: 1, loop: true }));

interface Context {
  key: string;
  results: Results;
  id: string;
  /** The index of the case's result that answers for its steps. */
  head: number;
  table: StepTable;
  frames: PlayFrame[];
  joints: Map<Id, number>;
  cache: Map<number, Float32Array>;
  loading: Map<number, Promise<Float32Array | null>>;
  cap: number;
}

let ctx: Context | null = null;
/** The case time the clock is at. */
let clock = 0;
let raf = 0;
let last = 0;
/** The step the clock waits for. */
let pending: number | null = null;

/** The displacements of result `j` (loaded already, else fetched without keeping them among the loaded cases). */
async function displacementsOf(r: Results, j: number): Promise<ModeShape | null> {
  const c = r.cases[j];
  if (!c) return null;
  const now = useStore.getState().results?.cases[j];
  if (now && now.id === c.id && now.step === c.step && hasKind(now, "primary")) return now.displacements;
  const part = await backend.resultKind(j, "primary").catch(() => null);
  return part?.displacements ?? null;
}

/** A saved step's joint displacements: made by the desktop app for any row, else a kept row's result. */
async function rowShape(c: Pick<Context, "results" | "id" | "head">, row: StepRow): Promise<ModeShape | null> {
  const made = await backend.stepDisplacements(c.head, row.number).catch(() => null);
  if (made) return made;
  if (!isSnapshot(row)) return null;
  return displacementsOf(c.results, c.results.cases.findIndex((x) => x.id === c.id && x.step === row.number && !x.transient));
}

/** Step `i`'s values: kept, or fetched once (the oldest kept dropped past the budget). */
function loadFrame(c: Context, i: number): Promise<Float32Array | null> {
  const have = c.cache.get(i);
  if (have) {
    c.cache.delete(i);
    c.cache.set(i, have);
    return Promise.resolve(have);
  }
  let p = c.loading.get(i);
  if (!p) {
    p = rowShape(c, c.table.rows[c.frames[i].row]).then((shape) => {
      c.loading.delete(i);
      if (!shape?.length || ctx !== c) return null;
      const u = packShape(shape, c.joints);
      c.cache.set(i, u);
      while (c.cache.size > c.cap) c.cache.delete(c.cache.keys().next().value!);
      return u;
    });
    c.loading.set(i, p);
  }
  return p;
}

/** The largest displacement over the history and each contour's range: from its Max and Min, else over every step. */
async function historyPeak(c: Context): Promise<{ peak: number; ranges: PlayerState["ranges"] }> {
  const of = (step: "max" | "min") => c.results.cases.findIndex((x) => x.id === c.id && x.step === step);
  const [max, min] = await Promise.all([displacementsOf(c.results, of("max")), displacementsOf(c.results, of("min"))]);
  if (max?.length && min?.length) return { peak: envelopePeak(max, min), ranges: contourRanges(max, min) };
  let peak = 0;
  const all: Float32Array[] = [];
  for (let i = 0; i < c.frames.length; i++) {
    const u = await loadFrame(c, i);
    if (ctx !== c) return { peak: 0, ranges: null };
    if (u) {
      peak = Math.max(peak, stepPeak(u));
      all.push(u);
    }
  }
  return { peak, ranges: stepRanges(all) };
}

/** Plays case `id` of the results of run `run`, starting at its step `start` (else its first). */
export async function openPlayback(results: Results, run: number, id: string, start: number | null): Promise<void> {
  const key = `${run}|${id}`;
  if (ctx?.key === key) return;
  closePlayback();
  const head = results.cases.findIndex((x) => x.id === id && !!x.steps && !x.transient);
  const c: Context = { key, results, id, head, table: { coordinate: "time", rows: [] }, frames: [], joints: new Map(), cache: new Map(), loading: new Map(), cap: 4 };
  ctx = c;
  usePlayer.setState({ ...idle, key, status: "loading" });
  const fail = () => {
    if (ctx === c) usePlayer.setState({ status: "none" });
  };
  const table = head < 0 ? null : await stepTableFor(results, id, run);
  if (ctx !== c) return;
  if (!table?.rows.length) return fail();
  c.table = table;
  // Whether rows without kept values can be made (the desktop app): tried on the first such row.
  const loose = table.rows.find((r) => !isSnapshot(r));
  const probe = loose ? await backend.stepDisplacements(head, loose.number).catch(() => null) : null;
  if (ctx !== c) return;
  const keptOnly = !!loose && !probe;
  c.frames = playFrames(table, keptOnly);
  if (!c.frames.length) return fail();
  const at = Math.max(0, c.frames.findIndex((f) => f.number === start));
  const first = await rowShape(c, table.rows[c.frames[at].row]);
  if (ctx !== c) return;
  if (!first?.length) return fail();
  const joints = first.map((d) => d.node);
  c.joints = new Map(joints.map((j, i) => [j, i]));
  c.cap = Math.max(4, Math.floor(BUDGET / (24 * joints.length)));
  const u = packShape(first, c.joints);
  c.cache.set(at, u);
  const { peak, ranges } = await historyPeak(c);
  if (ctx !== c) return;
  clock = c.frames[at].time;
  usePlayer.setState({ status: "ready", frames: c.frames, keptOnly, joints, peak, ranges, index: at, shape: u });
}

/** Stops and forgets the playback (its kept steps too). */
export function closePlayback() {
  cancelAnimationFrame(raf);
  ctx = null;
  pending = null;
  if (usePlayer.getState().key !== null) usePlayer.setState({ ...idle });
}

/** Draws step `k` (in time order, from 0) once its values are here; false when there is none to draw. */
export async function drawStep(k: number): Promise<boolean> {
  const c = ctx;
  if (!c || usePlayer.getState().status !== "ready") return false;
  const i = Math.max(0, Math.min(c.frames.length - 1, Math.round(k)));
  const u = await loadFrame(c, i);
  if (!u || ctx !== c) return false;
  clock = c.frames[i].time;
  usePlayer.setState({ index: i, shape: u });
  return true;
}

export function play() {
  const s = usePlayer.getState();
  if (!ctx || s.status !== "ready" || s.playing) return;
  // At the end: from the start again.
  if (s.index >= s.frames.length - 1) clock = s.frames[0].time;
  usePlayer.setState({ playing: true });
  last = performance.now();
  raf = requestAnimationFrame(tick);
}

export function pause() {
  cancelAnimationFrame(raf);
  if (usePlayer.getState().playing) usePlayer.setState({ playing: false, waiting: false });
}

export const setPlayback = (p: Partial<Pick<PlayerState, "speed" | "loop">>) => usePlayer.setState(p);

function show(c: Context, k: number, u: Float32Array) {
  if (usePlayer.getState().index !== k || usePlayer.getState().shape !== u) usePlayer.setState({ index: k, shape: u });
  // The steps the next moments will draw, fetched ahead.
  const s = usePlayer.getState();
  let t = clock;
  for (let j = 0; j < 30 && c.loading.size < AHEAD; j++) {
    const n = advance(c.frames, t, 1 / 60, s.speed, s.loop);
    t = n.t;
    const i = frameAt(c.frames, t);
    if (!c.cache.has(i) && !c.loading.has(i)) void loadFrame(c, i);
    if (n.done) break;
  }
}

function tick(now: number) {
  const c = ctx;
  const s = usePlayer.getState();
  if (!c || !s.playing) return;
  raf = requestAnimationFrame(tick);
  // A long pause (a hidden window) counts as one short step.
  const wall = Math.min(0.1, Math.max(0, (now - last) / 1000));
  last = now;
  if (pending !== null) return;
  const next = advance(c.frames, clock, wall, s.speed, s.loop);
  clock = next.t;
  const k = frameAt(c.frames, clock);
  // The latest step here between the one drawn and the clock's (steps skipped when the clock runs ahead of the screen).
  const low = k >= s.index ? s.index + 1 : 0;
  for (let j = k; j >= low && j > k - 64; j--) {
    const u = c.cache.get(j);
    if (!u) continue;
    show(c, j, u);
    if (j !== k && !c.loading.has(k)) void loadFrame(c, k);
    if (next.done && j === k) pause();
    return;
  }
  if (k === s.index && s.shape) {
    if (next.done) pause();
    return;
  }
  // None here: the clock waits for the step.
  pending = k;
  usePlayer.setState({ waiting: true });
  void loadFrame(c, k).then((u) => {
    if (ctx !== c) return;
    pending = null;
    last = performance.now();
    usePlayer.setState({ waiting: false });
    if (u) show(c, k, u);
    if (next.done) pause();
  });
}

/**
 * Opens the playback when a view shows a history case's deformed shape with Animate on, and closes it otherwise
 * (mounted once, in the window).
 */
export function useHistoryPlayback() {
  const results = useStore((s) => s.results);
  const run = useStore((s) => s.resultsRun);
  const on = useStore((s) => s.display.mode === "deformed" && s.display.animateDeformed);
  const caseId = useStore((s) => s.display.caseId);
  const c = results && on ? caseOf(results, caseId) : undefined;
  const id = c && playable(c) ? c.id : null;
  useEffect(() => {
    const s = useStore.getState();
    if (!s.results || id === null) return closePlayback();
    const shown = caseOf(s.results, s.display.caseId);
    void openPlayback(s.results, run, id, typeof shown?.step === "number" ? shown.step : null);
  }, [id, run]);
}
