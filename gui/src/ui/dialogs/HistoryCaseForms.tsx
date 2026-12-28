// The history case (modal and direct-integration) and buckling case forms in Define > Load Cases:
// shared loads, output grid with warnings, proportional and modal damping, and snapshots; direct integration
// adds nonlinear/start-case/P-Delta, Newmark/HHT, substeps, tolerance, mass source, Rayleigh (+ fiber damping),
// optional modal damping, and envelope selection. Both history forms start from the saved case so unshown fields
// (such as output.histories or unknown fields) are kept on Apply. Saved through `historyCase.set` / `bucklingCase.set`.

import { useState } from "react";

import { runCommand } from "../../commands/registry";
import { t, type Key } from "../../i18n";
import { massSourceIds, modalIds, modalResultsOf } from "../../model/caseSet";
import { continuableCases, namableHistories, stiffnessCases } from "../../model/ops";
import { modelHasNonlinearLink } from "../../model/ops/time";
import { isStagedCase } from "../../model/stages";
import { gridWarnings, proposedGrid, showHingeDamping, stripDirectOnlyFields, stripModalOnlyFields } from "../../model/timeHistory";
import type {
  BucklingCase,
  EnvelopeKind,
  FactorPolicy,
  HistoryCase,
  HistoryIntegration,
  HistoryIterations,
  HistoryLoad,
  LineSearchControl,
  ModalDamping,
  Model,
  OnNoBalance,
  ProportionalDamping,
  RayleighDamping,
} from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { NumberField, parseNumber } from "../Dialog";
import { UNSTRESSED } from "./CaseSetForms";
import { EmptyListHint } from "./EmptyListHint";
import { runInForm } from "./runInForm";

type LoadKind = "motion" | "accel" | "pattern";

interface LoadRow {
  kind: LoadKind;
  motion: string;
  dir: "X" | "Y" | "Z";
  pattern: string;
  fn: string;
  scale: string;
  angle: string;
  arrival: string;
  timeFactor: string;
}

type ProportionalKind = "coefficients" | "twoPeriods" | "twoFrequencies";
type DampingKind = "ratio" | "period" | "frequency" | ProportionalKind;
type RayleighKind = "none" | ProportionalKind | "periodRatios";

interface ProportionalState {
  mass: string;
  stiff: string;
  at1: string;
  at2: string;
  r1: string;
  r2: string;
}

interface ModalDampingState {
  kind: DampingKind;
  ratio: string;
  table: string;
  prop: ProportionalState;
  overrides: string;
  maxFrequency: string;
}

const ENVELOPE_KINDS: readonly EnvelopeKind[] = ["primary", "frames", "shells", "stories", "piers", "components"];

const kindOfLoad = (l: HistoryLoad): LoadKind => (l.motion !== undefined ? "motion" : l.dir !== undefined ? "accel" : "pattern");

/** Pairs typed one per line (two numbers each; null when a line is not). */
function readPairs(text: string): [number, number][] | null {
  const out: [number, number][] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const n = line.trim().split(/[\s,;]+/).map(Number);
    if (n.length !== 2 || !n.every(Number.isFinite)) return null;
    out.push([n[0], n[1]]);
  }
  return out;
}
const pairsText = (p: [number, number][] | undefined) => (p ?? []).map(([a, b]) => `${inputNumber(a)}\t${inputNumber(b)}`).join("\n");

function proportionalKindOf(p?: ProportionalDamping): ProportionalKind {
  return p?.periods ? "twoPeriods" : p?.frequencies ? "twoFrequencies" : "coefficients";
}

function rayleighKindOf(r?: RayleighDamping): RayleighKind {
  if (!r) return "none";
  return r.period_ratios ? "periodRatios" : proportionalKindOf(r);
}

function dampingKind(d?: ModalDamping): DampingKind {
  if (!d || d.ratio !== undefined) return "ratio";
  if (d.by_period?.length) return "period";
  if (d.by_frequency?.length) return "frequency";
  return proportionalKindOf(d.proportional);
}

function initProportionalState(p?: ProportionalDamping & { period_ratios?: [number, number] }): ProportionalState {
  const at = p?.period_ratios ?? p?.periods ?? p?.frequencies;
  return {
    mass: inputNumber(p?.mass ?? 0),
    stiff: inputNumber(p?.stiffness ?? 0),
    at1: at ? inputNumber(at[0]) : "",
    at2: at ? inputNumber(at[1]) : "",
    r1: p?.ratios ? inputNumber(p.ratios[0]) : "0.05",
    r2: p?.ratios ? inputNumber(p.ratios[1]) : "0.05",
  };
}

function parseProportional(kind: ProportionalKind, s: ProportionalState): ProportionalDamping | null {
  if (kind === "coefficients") {
    const [a, b] = [parseNumber(s.mass, true), parseNumber(s.stiff, true)];
    if (a === null || b === null) return null;
    return { mass: a, stiffness: b };
  }
  const v = [s.at1, s.at2, s.r1, s.r2].map((x) => parseNumber(x));
  if (v.some((x) => x === null)) return null;
  const two: [number, number] = [v[0]!, v[1]!];
  return { ...(kind === "twoPeriods" ? { periods: two } : { frequencies: two }), ratios: [v[2]!, v[3]!] };
}

function initModalDampingState(d?: ModalDamping): ModalDampingState {
  return {
    kind: dampingKind(d),
    ratio: inputNumber(d?.ratio ?? 0.05),
    table: pairsText(d?.by_period ?? d?.by_frequency),
    prop: initProportionalState(d?.proportional),
    overrides: pairsText(d?.overrides?.map((o) => [o.mode, o.ratio] as [number, number])),
    maxFrequency: d?.max_frequency !== undefined ? inputNumber(d.max_frequency) : "",
  };
}

function parseModalDamping(s: ModalDampingState, allowMaxFrequency = false): ModalDamping | null {
  let out: ModalDamping;
  if (s.kind === "ratio") {
    const v = parseNumber(s.ratio);
    if (v === null) return null;
    out = { ratio: v };
  } else if (s.kind === "period" || s.kind === "frequency") {
    const p = readPairs(s.table);
    if (!p) return null;
    out = s.kind === "period" ? { by_period: p } : { by_frequency: p };
  } else {
    const p = parseProportional(s.kind, s.prop);
    if (!p) return null;
    out = { proportional: p };
  }
  const o = readPairs(s.overrides);
  if (!o) return null;
  if (o.length) out.overrides = o.map(([mode, r]) => ({ mode, ratio: r }));
  if (allowMaxFrequency && s.maxFrequency.trim()) {
    const mf = parseNumber(s.maxFrequency);
    if (mf === null) return null;
    out.max_frequency = mf;
  }
  return out;
}

function makeDefaultRow(model: Model): LoadRow {
  const motions = (model.ground_motions ?? []).map((g) => g.id);
  const fns = (model.time_functions ?? []).map((f) => f.id);
  const patterns = model.load_patterns.map((p) => p.id);
  return {
    kind: motions.length ? "motion" : "accel",
    motion: motions[0] ?? "",
    dir: "X",
    pattern: patterns[0] ?? "",
    fn: fns[0] ?? "",
    scale: "1",
    angle: "0",
    arrival: "0",
    timeFactor: "1",
  };
}

function initLoadRows(model: Model, c?: HistoryCase): LoadRow[] {
  const def = makeDefaultRow(model);
  if (!c) return [def];
  return c.loads.map((l) => ({
    ...def,
    kind: kindOfLoad(l),
    motion: l.motion ?? def.motion,
    dir: l.dir ?? "X",
    pattern: l.pattern ?? def.pattern,
    fn: l.function ?? def.fn,
    scale: inputNumber(l.scale ?? 1),
    angle: inputNumber(l.angle ?? 0),
    arrival: inputNumber(l.arrival ?? 0),
    timeFactor: inputNumber(l.time_factor ?? 1),
  }));
}

function parseLoadRows(rows: LoadRow[]): HistoryLoad[] | null {
  const out: HistoryLoad[] = [];
  for (const r of rows) {
    const [scale, angle, arrival, tf] = [r.scale, r.angle, r.arrival, r.timeFactor].map((x) => parseNumber(x));
    if (scale === null || angle === null || arrival === null || tf === null) return null;
    const timing = { scale, angle, arrival, time_factor: tf };
    if (r.kind === "motion") out.push({ motion: r.motion, ...timing });
    else if (r.kind === "accel") out.push({ dir: r.dir, function: r.fn, ...timing });
    else out.push({ pattern: r.pattern, function: r.fn, ...timing });
  }
  return out;
}

function hasWallReinforcement(model: Model): boolean {
  return model.area_sections.some((s) => !!s.wall_reinforcement) || model.areas.some((a) => !!a.wall_reinforcement);
}

/** Shared loads table for modal and direct-integration history cases. */
function HistoryLoadsEditor({ model, rows, setRows }: { model: Model; rows: LoadRow[]; setRows(next: LoadRow[]): void }) {
  const motions = (model.ground_motions ?? []).map((g) => g.id);
  const fns = (model.time_functions ?? []).map((f) => f.id);
  const patterns = model.load_patterns.map((p) => p.id);
  const put = (i: number, patch: Partial<LoadRow>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const select = (label: string, value: string, options: string[], set: (v: string) => void) => (
    <select aria-label={label} value={value} onChange={(e) => set(e.target.value)}>
      {[...new Set([...options, ...(value ? [value] : [])])].map((x) => (
        <option key={x}>{x}</option>
      ))}
    </select>
  );
  return (
    <>
      <h4>{t("hc.loads")}</h4>
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("hc.loadKind")}</th>
            <th>{t("hc.what")}</th>
            <th>{t("hc.function")}</th>
            <th>{t("hc.scale")}</th>
            <th>{t("hc.angle")}</th>
            <th>{t("hc.arrival")}</th>
            <th>{t("hc.timeFactor")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                <select aria-label={t("hc.loadKindN", { n: i + 1 })} value={r.kind} onChange={(e) => put(i, { kind: e.target.value as LoadKind })}>
                  <option value="motion">{t("hc.kindMotion")}</option>
                  <option value="accel">{t("hc.kindAccel")}</option>
                  <option value="pattern">{t("hc.kindPattern")}</option>
                </select>
              </td>
              <td>
                {r.kind === "motion"
                  ? select(t("hc.motionN", { n: i + 1 }), r.motion, motions, (v) => put(i, { motion: v }))
                  : r.kind === "accel"
                    ? select(t("hc.dirN", { n: i + 1 }), r.dir, ["X", "Y", "Z"], (v) => put(i, { dir: v as LoadRow["dir"] }))
                    : select(t("hc.patternN", { n: i + 1 }), r.pattern, patterns, (v) => put(i, { pattern: v }))}
              </td>
              <td>{r.kind === "motion" ? <span className="hint">{t("hc.fromMotion")}</span> : select(t("hc.functionN", { n: i + 1 }), r.fn, fns, (v) => put(i, { fn: v }))}</td>
              {(["scale", "angle", "arrival", "timeFactor"] as const).map((k) => (
                <td key={k}>
                  <input aria-label={t(`hc.${k}N` as "hc.scaleN", { n: i + 1 })} value={r[k]} onChange={(e) => put(i, { [k]: e.target.value })} style={{ width: 56 }} />
                </td>
              ))}
              <td>
                <button aria-label={t("hc.removeLoad", { n: i + 1 })} onClick={() => setRows(rows.filter((_, k) => k !== i))}>
                  ✕
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <button onClick={() => setRows([...rows, makeDefaultRow(model)])}>{t("hc.addLoad")}</button>
      {fns.length === 0 && rows.some((r) => r.kind !== "motion") && (
        <EmptyListHint text={t("tfx.noFunctionsLoad")} button={t("tfx.openFunctions")} dialog="timeFunctions" />
      )}
      {motions.length === 0 && rows.some((r) => r.kind === "motion") && <EmptyListHint text={t("tfx.noMotions")} button={t("tfx.openMotions")} dialog="groundMotions" />}
      <p className="hint">{t("hc.loadsHint")}</p>
    </>
  );
}

/** Shared output steps grid with record-grid proposal and coarse/short warnings. */
function HistoryStepsEditor({
  model,
  loads,
  count,
  setCount,
  dt,
  setDt,
}: {
  model: Model;
  loads: HistoryLoad[] | null;
  count: string;
  setCount(v: string): void;
  dt: string;
  setDt(v: string): void;
}) {
  const [n, s] = [parseNumber(count), parseNumber(dt)];
  const stepsNow = n === null || s === null ? null : { count: n, dt: s };
  const warn = loads && stepsNow ? gridWarnings(model, { loads, steps: stepsNow }) : {};
  const proposal = loads ? proposedGrid(model, loads) : null;
  return (
    <>
      <h4>{t("hc.output")}</h4>
      <div className="row">
        <NumberField label={t("hc.count")} value={count} onChange={setCount} width={70} />
        <NumberField label={t("hc.dt")} value={dt} onChange={setDt} unit="s" width={70} />
        <button
          disabled={!proposal}
          onClick={() => {
            if (!proposal) return;
            setDt(inputNumber(proposal.dt));
            setCount(String(proposal.count));
          }}
        >
          {t("hc.useRecords")}
        </button>
      </div>
      {warn.coarse && <p className="hint note warning">{t("hc.warnCoarse", { step: inputNumber(warn.coarse.step) })}</p>}
      {warn.short && <p className="hint note warning">{t("hc.warnShort", { end: inputNumber(warn.short.end) })}</p>}
    </>
  );
}

/** Shared proportional (Rayleigh) damping fields: coefficients or two periods/frequencies + two ratios. */
function ProportionalDampingFields({ kind, state, setState }: { kind: ProportionalKind; state: ProportionalState; setState(next: ProportionalState): void }) {
  const put = (patch: Partial<ProportionalState>) => setState({ ...state, ...patch });
  if (kind === "coefficients") {
    return (
      <div className="row">
        <NumberField label={t("hc.massCoef")} value={state.mass} onChange={(v) => put({ mass: v })} unit="1/s" width={70} />
        <NumberField label={t("hc.stiffCoef")} value={state.stiff} onChange={(v) => put({ stiff: v })} unit="s" width={70} />
      </div>
    );
  }
  return (
    <div className="row">
      <NumberField label={t(kind === "twoPeriods" ? "hc.period1" : "hc.frequency1")} value={state.at1} onChange={(v) => put({ at1: v })} unit={kind === "twoPeriods" ? "s" : "Hz"} width={60} />
      <NumberField label={t("hc.ratio1")} value={state.r1} onChange={(v) => put({ r1: v })} width={60} />
      <NumberField label={t(kind === "twoPeriods" ? "hc.period2" : "hc.frequency2")} value={state.at2} onChange={(v) => put({ at2: v })} unit={kind === "twoPeriods" ? "s" : "Hz"} width={60} />
      <NumberField label={t("hc.ratio2")} value={state.r2} onChange={(v) => put({ r2: v })} width={60} />
    </div>
  );
}

/** Shared modal damping editor (damping kind, ratio/table/proportional, mode overrides, optional frequency cap). */
function ModalDampingEditor({
  state,
  setState,
  showMaxFrequency = false,
}: {
  state: ModalDampingState;
  setState(next: ModalDampingState): void;
  showMaxFrequency?: boolean;
}) {
  const put = (patch: Partial<ModalDampingState>) => setState({ ...state, ...patch });
  return (
    <>
      <label className="row">
        <span>{t("hc.dampingKind")}</span>
        <select aria-label={t("hc.dampingKind")} value={state.kind} onChange={(e) => put({ kind: e.target.value as DampingKind })}>
          {(["ratio", "period", "frequency", "coefficients", "twoPeriods", "twoFrequencies"] as const).map((k) => (
            <option key={k} value={k}>
              {t(`hc.damp.${k}` as "hc.damp.ratio")}
            </option>
          ))}
        </select>
      </label>
      {state.kind === "ratio" && <NumberField label={t("hc.ratio")} value={state.ratio} onChange={(v) => put({ ratio: v })} width={70} />}
      {(state.kind === "period" || state.kind === "frequency") && (
        <label className="field">
          <span className="field-label">{t(state.kind === "period" ? "hc.tablePeriod" : "hc.tableFrequency")}</span>
          <textarea aria-label={t(state.kind === "period" ? "hc.tablePeriod" : "hc.tableFrequency")} rows={4} cols={24} value={state.table} onChange={(e) => put({ table: e.target.value })} />
        </label>
      )}
      {(state.kind === "coefficients" || state.kind === "twoPeriods" || state.kind === "twoFrequencies") && (
        <ProportionalDampingFields kind={state.kind} state={state.prop} setState={(prop) => put({ prop })} />
      )}
      <label className="field">
        <span className="field-label">{t("hc.overrides")}</span>
        <textarea aria-label={t("hc.overrides")} rows={2} cols={24} value={state.overrides} onChange={(e) => put({ overrides: e.target.value })} />
      </label>
      {showMaxFrequency && (
        <>
          <NumberField label={t("hc.maxFrequency")} value={state.maxFrequency} onChange={(v) => put({ maxFrequency: v })} unit="Hz" width={70} />
          <p className="hint">{t("hc.maxFrequencyHint")}</p>
        </>
      )}
    </>
  );
}

/** Shared snapshots editor (at peak of monitors + explicit times). */
function HistorySnapshotsEditor({
  monitors,
  peaks,
  setPeaks,
  times,
  setTimes,
}: {
  monitors: string[];
  peaks: string[];
  setPeaks(next: string[]): void;
  times: string;
  setTimes(next: string): void;
}) {
  return (
    <>
      <h4>{t("hc.snapshots")}</h4>
      {monitors.length > 0 && (
        <div className="row checks">
          <span>{t("hc.atPeakOf")}</span>
          {monitors.map((x) => (
            <label key={x} className="check">
              <input type="checkbox" aria-label={t("hc.peakOf", { id: x })} checked={peaks.includes(x)} onChange={(e) => setPeaks(e.target.checked ? [...peaks, x] : peaks.filter((p) => p !== x))} /> {x}
            </label>
          ))}
        </div>
      )}
      <NumberField label={t("hc.times")} value={times} onChange={setTimes} width={160} />
    </>
  );
}

export interface ModalHistoryFormState {
  id: string;
  modal: string;
  rows: LoadRow[];
  count: string;
  dt: string;
  periodic: boolean;
  nonlinear: boolean;
  substepMax: string;
  substepMin: string;
  tolerance: string;
  dampingState: ModalDampingState;
  peaks: string[];
  times: string;
}

export function initialModalHistoryFormState(model: Model, c?: HistoryCase): ModalHistoryFormState {
  return {
    id: c?.id ?? "",
    modal: c?.modal ?? "",
    rows: initLoadRows(model, c),
    count: String(c?.steps.count ?? 1000),
    dt: inputNumber(c?.steps.dt ?? 0.01),
    periodic: c?.start === "periodic",
    nonlinear: c?.nonlinear === true && (c.type === "modal" || modelHasNonlinearLink(model)),
    substepMax: c?.substeps?.max !== undefined ? inputNumber(c.substeps.max) : "",
    substepMin: c?.substeps?.min !== undefined ? inputNumber(c.substeps.min) : "",
    tolerance: c?.tolerance !== undefined ? inputNumber(c.tolerance) : "",
    dampingState: initModalDampingState(c?.damping?.modal),
    peaks: c?.output?.snapshots?.at_peak_of ?? [],
    times: (c?.output?.snapshots?.times ?? []).map(inputNumber).join(" "),
  };
}

export function buildModalHistorySpec(c: HistoryCase | undefined, st: ModalHistoryFormState): HistoryCase | null {
  const l = parseLoadRows(st.rows);
  const [n, stepDt] = [parseNumber(st.count), parseNumber(st.dt)];
  const s = n === null || stepDt === null ? null : { count: n, dt: stepDt };
  const dmp = parseModalDamping(st.dampingState);
  const tm = st.times.trim() ? st.times.trim().split(/[\s,;]+/).map(Number) : [];
  if (!l || !s || !dmp || tm.some((x) => !Number.isFinite(x))) return null;

  let substeps: { max?: number; min?: number } | undefined;
  let tol: number | undefined;
  let method: string | undefined;
  if (st.nonlinear) {
    if (st.substepMax.trim() || st.substepMin.trim()) {
      const mx = st.substepMax.trim() ? parseNumber(st.substepMax) : undefined;
      const mn = st.substepMin.trim() ? parseNumber(st.substepMin) : undefined;
      if (mx === null || mn === null) return null;
      substeps = { ...(mx !== undefined ? { max: mx } : {}), ...(mn !== undefined ? { min: mn } : {}) };
    }
    if (st.tolerance.trim()) {
      const v = parseNumber(st.tolerance);
      if (v === null) return null;
      tol = v;
    }
    method = c?.method;
  } else if (c && c.nonlinear !== true) {
    // Keep any invalid fast-history fields already on a saved linear modal case so Apply refuses them as the solver does.
    substeps = c.substeps;
    tol = c.tolerance;
    method = c.method;
  }

  // Start from the saved case so unshown fields (e.g. output.histories, unknown fields) survive.
  const nextOutput: NonNullable<HistoryCase["output"]> = { ...(c?.output ?? {}) };
  if (st.peaks.length || tm.length) {
    nextOutput.snapshots = { ...(st.peaks.length ? { at_peak_of: st.peaks } : {}), ...(tm.length ? { times: tm } : {}) };
  } else {
    delete nextOutput.snapshots;
  }
  delete nextOutput.envelopes;

  const isDefaultModalDamp =
    dmp.ratio === 0.05 &&
    dmp.by_period === undefined &&
    dmp.by_frequency === undefined &&
    dmp.proportional === undefined &&
    dmp.overrides === undefined &&
    dmp.max_frequency === undefined;
  const damping = c?.damping === undefined && isDefaultModalDamp ? undefined : { modal: dmp };

  return stripDirectOnlyFields({
    ...(c ?? ({} as HistoryCase)),
    id: st.id,
    type: "modal",
    modal: st.modal || undefined,
    loads: l,
    steps: s,
    start: st.periodic ? "periodic" : undefined,
    nonlinear: st.nonlinear ? true : undefined,
    method,
    substeps,
    tolerance: tol,
    damping,
    output: Object.keys(nextOutput).length ? nextOutput : undefined,
  });
}

/** A modal history case in Define > Load Cases. */
export function HistoryCaseForm({ historyCase: c, onSaved, typeSelect }: { historyCase?: HistoryCase; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const monitors = (model.monitors ?? []).map((x) => x.id);
  const hasLinkLaw = modelHasNonlinearLink(model);
  const init = initialModalHistoryFormState(model, c);
  const [id, setId] = useState(init.id);
  const [modal, setModal] = useState(init.modal);
  const [rows, setRows] = useState<LoadRow[]>(() => init.rows);
  const [count, setCount] = useState(init.count);
  const [dt, setDt] = useState(init.dt);
  const [periodic, setPeriodic] = useState(init.periodic);
  const [nonlinear, setNonlinear] = useState(init.nonlinear);
  const [substepMax, setSubstepMax] = useState(init.substepMax);
  const [substepMin, setSubstepMin] = useState(init.substepMin);
  const [tolerance, setTolerance] = useState(init.tolerance);
  const [dampingState, setDampingState] = useState<ModalDampingState>(() => init.dampingState);
  const [peaks, setPeaks] = useState<string[]>(init.peaks);
  const [times, setTimes] = useState(init.times);
  const [error, setError] = useState("");

  const loadsNow = parseLoadRows(rows);
  const effSubstepMax = parseNumber(substepMax.trim() ? substepMax : dt);
  const substepMinPlaceholder = effSubstepMax !== null && effSubstepMax > 0 ? inputNumber(effSubstepMax / 128) : "";

  const save = () => {
    const hc = buildModalHistorySpec(c, {
      id,
      modal,
      rows,
      count,
      dt,
      periodic,
      nonlinear,
      substepMax,
      substepMin,
      tolerance,
      dampingState,
      peaks,
      times,
    });
    if (!hc) return setError(t("dlg.enterNumbers"));
    if (runInForm(() => runCommand("historyCase.set", { oldId: c?.id ?? null, historyCase: hc }), setError)) onSaved(id.trim());
  };

  return (
    <div className="define-form combo-form">
      <h4>{c ? t("df.loadCase", { id: c.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("hc.modal")}</span>
        <select aria-label={t("hc.modal")} value={modal} onChange={(e) => setModal(e.target.value)}>
          <option value="">{t("hc.modalFirst")}</option>
          {modalIds(model).map((x) => (
            <option key={x}>{x}</option>
          ))}
        </select>
      </label>
      <label className="check" title={!hasLinkLaw ? t("hc.fastNoLinksTip") : undefined}>
        <input
          type="checkbox"
          aria-label={t("hc.fastNonlinear")}
          checked={nonlinear}
          disabled={!hasLinkLaw && !nonlinear}
          onChange={(e) => {
            const on = e.target.checked;
            setNonlinear(on);
            if (on) setPeriodic(false);
          }}
        />{" "}
        {t("hc.fastNonlinear")}
      </label>
      {!hasLinkLaw && <p className="hint note">{t("hc.fastNoLinksTip")}</p>}
      {nonlinear && (
        <>
          <div className="row">
            <NumberField label={t("hc.substepMax")} value={substepMax} onChange={setSubstepMax} unit="s" width={70} />
            <NumberField label={t("hc.substepMin")} value={substepMin} onChange={setSubstepMin} unit="s" width={70} placeholder={substepMinPlaceholder} />
            <NumberField label={t("hc.tolerance")} value={tolerance} onChange={setTolerance} width={70} placeholder="1e-5" />
          </div>
          <p className="hint">{t("hc.fastSubstepsHint")}</p>
          <p className="hint">{t("hc.fastLinksOnlyHint")}</p>
        </>
      )}
      <HistoryLoadsEditor model={model} rows={rows} setRows={setRows} />
      <HistoryStepsEditor model={model} loads={loadsNow} count={count} setCount={setCount} dt={dt} setDt={setDt} />
      <label className="check" title={nonlinear ? t("hc.fastNoPeriodicTip") : undefined}>
        <input
          type="checkbox"
          aria-label={t("hc.periodic")}
          checked={periodic}
          disabled={nonlinear}
          onChange={(e) => setPeriodic(e.target.checked)}
        />{" "}
        {t("hc.periodic")}
      </label>
      <h4>{t("hc.damping")}</h4>
      <ModalDampingEditor state={dampingState} setState={setDampingState} />
      <HistorySnapshotsEditor monitors={monitors} peaks={peaks} setPeaks={setPeaks} times={times} setTimes={setTimes} />
      <p className="hint">{t("hc.hint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {c ? t("dlg.apply") : t("dlg.add")}
        </button>
        {c && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("historyCase.delete", { id: c.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

export interface DirectHistoryFormState {
  id: string;
  nonlinear: boolean;
  continueFrom: string;
  pdelta: boolean;
  firstValue: "balanced" | "applied";
  rows: LoadRow[];
  count: string;
  dt: string;
  integMethod: "newmark" | "hht";
  gamma: string;
  beta: string;
  alpha: string;
  substepMax: string;
  substepMin: string;
  tolerance: string;
  factor: "" | FactorPolicy;
  iterNewton: string;
  iterStall: string;
  iterStallOff: boolean;
  lsTrials: string;
  lsTol: string;
  noBalKind: "" | "stop" | "carry";
  noBalLimit: string;
  noBalInARow: string;
  massSource: string;
  rayleighKind: RayleighKind;
  rayleighProp: ProportionalState;
  rayleighMode: string;
  fiberDamping: "" | "initial" | "tangent";
  hingeDamping: "undamped" | "initial" | "member";
  useModalDamp: boolean;
  modal: string;
  modalDampState: ModalDampingState;
  envelopes: EnvelopeKind[];
  envelopesDirty: boolean;
  peaks: string[];
  times: string;
}

export function initialDirectHistoryFormState(model: Model, c?: HistoryCase): DirectHistoryFormState {
  const initInteg = c?.integration;
  const initNb = c?.on_no_balance;
  const r0 = c?.damping?.rayleigh;
  return {
    id: c?.id ?? "",
    nonlinear: c?.nonlinear === true,
    continueFrom: c?.continue_from ?? "",
    pdelta: c?.geometry === "p-delta",
    firstValue: c?.first_value === "applied" ? "applied" : "balanced",
    rows: initLoadRows(model, c),
    count: String(c?.steps.count ?? 1000),
    dt: inputNumber(c?.steps.dt ?? 0.01),
    integMethod: initInteg?.method === "hht" ? "hht" : "newmark",
    gamma: initInteg?.method === "newmark" && initInteg.gamma !== undefined ? inputNumber(initInteg.gamma) : "0.5",
    beta: initInteg?.method === "newmark" && initInteg.beta !== undefined ? inputNumber(initInteg.beta) : "0.25",
    alpha: initInteg?.method === "hht" ? inputNumber(initInteg.alpha) : "-0.1",
    substepMax: c?.substeps?.max !== undefined ? inputNumber(c.substeps.max) : "",
    substepMin: c?.substeps?.min !== undefined ? inputNumber(c.substeps.min) : "",
    tolerance: c?.tolerance !== undefined ? inputNumber(c.tolerance) : "",
    factor: c?.factor ?? "",
    iterNewton: c?.iterations?.newton !== undefined ? String(c.iterations.newton) : "",
    iterStall: c?.iterations?.stall === "off" ? "" : c?.iterations?.stall !== undefined ? String(c.iterations.stall) : "",
    iterStallOff: c?.iterations?.stall === "off",
    lsTrials: c?.line_search?.trials !== undefined ? String(c.line_search.trials) : "",
    lsTol: c?.line_search?.tolerance !== undefined ? inputNumber(c.line_search.tolerance) : "",
    noBalKind: initNb === "stop" ? "stop" : initNb && typeof initNb === "object" && initNb.action === "carry" ? "carry" : "",
    noBalLimit: initNb && typeof initNb === "object" ? inputNumber(initNb.limit) : "0.01",
    noBalInARow: initNb && typeof initNb === "object" ? String(initNb.in_a_row) : "20",
    massSource: c?.mass_source ?? "",
    rayleighKind: rayleighKindOf(r0),
    rayleighProp: initProportionalState(r0),
    rayleighMode: r0?.mode !== undefined ? String(r0.mode) : "",
    fiberDamping: r0?.fibers === "initial" || r0?.fibers === "tangent" ? r0.fibers : "",
    hingeDamping: r0?.hinges ?? "initial",
    useModalDamp: !!c?.damping?.modal,
    modal: c?.modal ?? "",
    modalDampState: initModalDampingState(c?.damping?.modal),
    envelopes: c?.output?.envelopes !== undefined ? ENVELOPE_KINDS.filter((k) => c.output!.envelopes!.includes(k)) : [...ENVELOPE_KINDS],
    envelopesDirty: false,
    peaks: c?.output?.snapshots?.at_peak_of ?? [],
    times: (c?.output?.snapshots?.times ?? []).map(inputNumber).join(" "),
  };
}

export function buildDirectHistorySpec(model: Model, c: HistoryCase | undefined, st: DirectHistoryFormState): HistoryCase | null {
  const modelHasPDeltaLoads = model.p_delta?.method === "loads" && (model.p_delta.loads?.length ?? 0) > 0;
  const hasWallFibers =
    hasWallReinforcement(model) ||
    (model.hinge_properties ?? []).some((p) => p.type === "fiber-frame" || p.type === "fiber-wall") ||
    (model.hinge_rules ?? []).some((r) => r.type === "fiber-frame" || r.type === "fiber-wall");
  const continuedHistory = st.nonlinear && st.continueFrom ? (model.history_cases ?? []).find((h) => h.id === st.continueFrom) : undefined;
  const startsFromHistory = !!continuedHistory;
  const r0 = c?.damping?.rayleigh;
  const hingeDampVisible = showHingeDamping(model, st.rayleighKind !== "none");

  const l = parseLoadRows(st.rows);
  const [n, stepDt] = [parseNumber(st.count), parseNumber(st.dt)];
  const s = n === null || stepDt === null ? null : { count: n, dt: stepDt };
  const tm = st.times.trim() ? st.times.trim().split(/[\s,;]+/).map(Number) : [];
  if (!l || !s || tm.some((x) => !Number.isFinite(x))) return null;

  let integration: HistoryIntegration | undefined;
  if (st.integMethod === "hht") {
    const a = parseNumber(st.alpha);
    if (a === null) return null;
    integration = { method: "hht", alpha: a };
  } else {
    const g = parseNumber(st.gamma);
    const b = parseNumber(st.beta);
    if (g === null || b === null) return null;
    if (g !== 0.5 || b !== 0.25) {
      integration = { method: "newmark", ...(g !== 0.5 ? { gamma: g } : {}), ...(b !== 0.25 ? { beta: b } : {}) };
    }
  }

  let substeps: { max?: number; min?: number } | undefined;
  if (st.substepMax.trim() || st.substepMin.trim()) {
    const mx = st.substepMax.trim() ? parseNumber(st.substepMax) : undefined;
    const mn = st.substepMin.trim() ? parseNumber(st.substepMin) : undefined;
    if (mx === null || mn === null) return null;
    substeps = { ...(mx !== undefined ? { max: mx } : {}), ...(mn !== undefined ? { min: mn } : {}) };
  }

  let tol: number | undefined;
  if (st.tolerance.trim()) {
    const v = parseNumber(st.tolerance);
    if (v === null) return null;
    tol = v;
  }

  let factorOut: FactorPolicy | undefined;
  let iterationsOut: HistoryIterations | undefined;
  let lineSearchOut: LineSearchControl | undefined;
  let onNoBalanceOut: OnNoBalance | undefined;
  if (st.nonlinear) {
    if (st.factor === "exact" || st.factor === "kept") factorOut = st.factor;
    const inw = st.iterNewton.trim() ? parseNumber(st.iterNewton) : undefined;
    const ist: number | "off" | null | undefined = st.iterStallOff
      ? "off"
      : st.iterStall.trim().toLowerCase() === "off"
        ? "off"
        : st.iterStall.trim()
          ? parseNumber(st.iterStall)
          : undefined;
    if (inw === null || ist === null) return null;
    if (inw !== undefined || ist !== undefined) {
      iterationsOut = {
        ...(inw !== undefined ? { newton: inw } : {}),
        ...(ist !== undefined ? { stall: ist } : {}),
      };
    }
    const lt = st.lsTrials.trim() ? parseNumber(st.lsTrials) : undefined;
    const ltol = st.lsTol.trim() ? parseNumber(st.lsTol) : undefined;
    if (lt === null || ltol === null) return null;
    if (lt !== undefined || ltol !== undefined) {
      lineSearchOut = {
        ...(lt !== undefined ? { trials: lt } : {}),
        ...(ltol !== undefined ? { tolerance: ltol } : {}),
      };
    }
    if (st.noBalKind === "stop") {
      onNoBalanceOut = "stop";
    } else if (st.noBalKind === "carry") {
      const lim = parseNumber(st.noBalLimit);
      const row = parseNumber(st.noBalInARow);
      if (lim === null || row === null) return null;
      onNoBalanceOut = { action: "carry", limit: lim, in_a_row: row };
    }
  }

  let rayleigh: RayleighDamping | undefined;
  if (st.rayleighKind !== "none") {
    const hinges = hingeDampVisible
      ? st.hingeDamping === "undamped" || st.hingeDamping === "member"
        ? st.hingeDamping
        : undefined
      : r0?.hinges;
    const fibers = st.nonlinear && hasWallFibers ? (st.fiberDamping || undefined) : r0?.fibers;
    const extras = {
      ...(fibers ? { fibers } : {}),
      ...(hinges !== undefined ? { hinges } : {}),
    };
    if (st.rayleighKind === "periodRatios") {
      const v = [st.rayleighProp.at1, st.rayleighProp.at2, st.rayleighProp.r1, st.rayleighProp.r2].map((x) => parseNumber(x));
      if (v.some((x) => x === null)) return null;
      const modeVal = st.rayleighMode.trim() ? parseNumber(st.rayleighMode) : undefined;
      if (modeVal === null) return null;
      rayleigh = {
        period_ratios: [v[0]!, v[1]!],
        ...(modeVal !== undefined ? { mode: modeVal } : {}),
        ratios: [v[2]!, v[3]!],
        ...extras,
      };
    } else {
      const p = parseProportional(st.rayleighKind, st.rayleighProp);
      if (!p) return null;
      rayleigh = { ...p, ...extras };
    }
  }

  let modalDamp: ModalDamping | undefined;
  if (st.useModalDamp) {
    const m = parseModalDamping(st.modalDampState, true);
    if (!m) return null;
    modalDamp = m;
  }

  const damping: HistoryCase["damping"] | undefined = rayleigh || modalDamp ? { ...(rayleigh ? { rayleigh } : {}), ...(modalDamp ? { modal: modalDamp } : {}) } : undefined;

  // Start from the saved case so unshown fields (e.g. output.histories, unknown fields) survive.
  const nextOutput: NonNullable<HistoryCase["output"]> = { ...(c?.output ?? {}) };
  if (st.peaks.length || tm.length) {
    nextOutput.snapshots = { ...(st.peaks.length ? { at_peak_of: st.peaks } : {}), ...(tm.length ? { times: tm } : {}) };
  } else {
    delete nextOutput.snapshots;
  }
  if (st.envelopesDirty || !c) {
    if (st.envelopes.length === ENVELOPE_KINDS.length) delete nextOutput.envelopes;
    else nextOutput.envelopes = st.envelopes;
  } else if (c.output?.envelopes !== undefined) {
    nextOutput.envelopes = [...c.output.envelopes];
  } else {
    delete nextOutput.envelopes;
  }

  const effStart = st.nonlinear && st.continueFrom ? st.continueFrom : undefined;
  let geometryOut: "none" | "p-delta" | undefined;
  if (st.nonlinear) {
    if (continuedHistory) {
      if (c?.continue_from === continuedHistory.id && c.geometry !== undefined && c.geometry === continuedHistory.geometry) {
        geometryOut = c.geometry;
      }
    } else if (effStart) {
      if (st.pdelta) geometryOut = "p-delta";
    } else if (st.pdelta && modelHasPDeltaLoads) {
      geometryOut = "p-delta";
    }
  }
  const firstValueOut = startsFromHistory && st.firstValue === "applied" ? "applied" : undefined;
  return stripModalOnlyFields({
    ...(c ?? ({} as HistoryCase)),
    id: st.id,
    type: "direct",
    nonlinear: st.nonlinear ? true : undefined,
    continue_from: effStart,
    geometry: geometryOut,
    first_value: firstValueOut,
    loads: l,
    steps: s,
    integration,
    substeps,
    tolerance: tol,
    factor: factorOut,
    iterations: iterationsOut,
    line_search: lineSearchOut,
    on_no_balance: onNoBalanceOut,
    mass_source: st.massSource || undefined,
    modal: (st.useModalDamp || st.rayleighKind === "periodRatios") && st.modal ? st.modal : undefined,
    damping,
    output: Object.keys(nextOutput).length ? nextOutput : undefined,
  });
}

/** A direct-integration history case in Define > Load Cases. */
export function DirectHistoryCaseForm({ historyCase: c, onSaved, typeSelect }: { historyCase?: HistoryCase; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const monitors = (model.monitors ?? []).map((x) => x.id);
  const nlStaticCases = continuableCases(model, null);
  const nlDirectHistories = namableHistories(model, c?.id ?? null);
  const startOptions = [...new Set([...nlStaticCases, ...nlDirectHistories, ...(c?.continue_from ? [c.continue_from] : [])])];
  const modelHasPDeltaLoads = model.p_delta?.method === "loads" && (model.p_delta.loads?.length ?? 0) > 0;
  const msOptions = [...new Set([...massSourceIds(model), ...(c?.mass_source ? [c.mass_source] : [])])];
  const modalOptions = [...new Set([...modalIds(model), ...(c?.modal ? [c.modal] : [])])];
  const hasWallFibers =
    hasWallReinforcement(model) ||
    (model.hinge_properties ?? []).some((p) => p.type === "fiber-frame" || p.type === "fiber-wall") ||
    (model.hinge_rules ?? []).some((r) => r.type === "fiber-frame" || r.type === "fiber-wall");

  const [init] = useState(() => initialDirectHistoryFormState(model, c));
  const [id, setId] = useState(init.id);
  const [nonlinear, setNonlinear] = useState(init.nonlinear);
  const [continueFrom, setContinueFrom] = useState(init.continueFrom);
  const [pdelta, setPdelta] = useState(init.pdelta);
  const [firstValue, setFirstValue] = useState<"balanced" | "applied">(init.firstValue);
  const continuedHistory = nonlinear && continueFrom ? (model.history_cases ?? []).find((h) => h.id === continueFrom) : undefined;
  const startsFromHistory = !!continuedHistory;
  const [rows, setRows] = useState<LoadRow[]>(init.rows);
  const [count, setCount] = useState(init.count);
  const [dt, setDt] = useState(init.dt);

  const [integMethod, setIntegMethod] = useState<"newmark" | "hht">(init.integMethod);
  const [gamma, setGamma] = useState(init.gamma);
  const [beta, setBeta] = useState(init.beta);
  const [alpha, setAlpha] = useState(init.alpha);

  const [substepMax, setSubstepMax] = useState(init.substepMax);
  const [substepMin, setSubstepMin] = useState(init.substepMin);
  const [tolerance, setTolerance] = useState(init.tolerance);
  const [factor, setFactor] = useState<"" | FactorPolicy>(init.factor);
  const [iterNewton, setIterNewton] = useState(init.iterNewton);
  const [iterStall, setIterStall] = useState(init.iterStall);
  const [iterStallOff, setIterStallOff] = useState(init.iterStallOff);
  const [lsTrials, setLsTrials] = useState(init.lsTrials);
  const [lsTol, setLsTol] = useState(init.lsTol);
  const [noBalKind, setNoBalKind] = useState<"" | "stop" | "carry">(init.noBalKind);
  const [noBalLimit, setNoBalLimit] = useState(init.noBalLimit);
  const [noBalInARow, setNoBalInARow] = useState(init.noBalInARow);
  const [massSource, setMassSource] = useState(init.massSource);

  const [rayleighKind, setRayleighKind] = useState<RayleighKind>(init.rayleighKind);
  const [rayleighProp, setRayleighProp] = useState<ProportionalState>(init.rayleighProp);
  const [rayleighMode, setRayleighMode] = useState(init.rayleighMode);
  const [fiberDamping, setFiberDamping] = useState<"" | "initial" | "tangent">(init.fiberDamping);
  const [hingeDamping, setHingeDamping] = useState<"undamped" | "initial" | "member">(init.hingeDamping);
  const hingeDampVisible = showHingeDamping(model, rayleighKind !== "none");

  const [useModalDamp, setUseModalDamp] = useState(init.useModalDamp);
  const [modal, setModal] = useState(init.modal);
  const [modalDampState, setModalDampState] = useState<ModalDampingState>(init.modalDampState);

  const computedPeriods = (() => {
    if (rayleighKind !== "periodRatios" || !modal) return null;
    const mr = modalResultsOf(results).find((x) => x.id === modal);
    if (!mr) return null;
    const modeNum = rayleighMode.trim() ? parseNumber(rayleighMode) : 1;
    const pr1 = parseNumber(rayleighProp.at1);
    const pr2 = parseNumber(rayleighProp.at2);
    if (modeNum === null || !Number.isInteger(modeNum) || modeNum < 1 || pr1 === null || pr2 === null || !(pr1 > 0) || !(pr2 > 0) || pr1 === pr2) return null;
    const modeRes = mr.modes.find((x) => x.mode === modeNum);
    if (!modeRes || !(modeRes.period > 0)) return null;
    return { mode: modeNum, period: modeRes.period, t1: pr1 * modeRes.period, t2: pr2 * modeRes.period };
  })();

  const [envelopes, setEnvelopes] = useState<EnvelopeKind[]>(init.envelopes);
  const [envelopesDirty, setEnvelopesDirty] = useState(init.envelopesDirty);
  const [peaks, setPeaks] = useState<string[]>(init.peaks);
  const [times, setTimes] = useState(init.times);
  const [error, setError] = useState("");

  const loadsNow = parseLoadRows(rows);
  const alphaNum = parseNumber(alpha);
  const hhtGamma = alphaNum !== null ? 0.5 - alphaNum : null;
  const hhtBeta = alphaNum !== null ? 0.25 * (1 - alphaNum) * (1 - alphaNum) : null;
  const effSubstepMax = parseNumber(substepMax.trim() ? substepMax : dt);
  const substepMinPlaceholder = effSubstepMax !== null && effSubstepMax > 0 ? inputNumber(effSubstepMax / 128) : "";

  const toggleEnvelope = (kind: EnvelopeKind, checked: boolean) => {
    setEnvelopesDirty(true);
    setEnvelopes(checked ? ENVELOPE_KINDS.filter((k) => k === kind || envelopes.includes(k)) : envelopes.filter((k) => k !== kind));
  };

  const save = () => {
    const hc = buildDirectHistorySpec(model, c, {
      id,
      nonlinear,
      continueFrom,
      pdelta,
      firstValue,
      rows,
      count,
      dt,
      integMethod,
      gamma,
      beta,
      alpha,
      substepMax,
      substepMin,
      tolerance,
      factor,
      iterNewton,
      iterStall,
      iterStallOff,
      lsTrials,
      lsTol,
      noBalKind,
      noBalLimit,
      noBalInARow,
      massSource,
      rayleighKind,
      rayleighProp,
      rayleighMode,
      fiberDamping,
      hingeDamping,
      useModalDamp,
      modal,
      modalDampState,
      envelopes,
      envelopesDirty,
      peaks,
      times,
    });
    if (!hc) return setError(t("dlg.enterNumbers"));
    if (runInForm(() => runCommand("historyCase.set", { oldId: c?.id ?? null, historyCase: hc }), setError)) onSaved(id.trim());
  };

  return (
    <div className="define-form combo-form">
      <h4>{c ? t("df.loadCase", { id: c.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="check">
        <input
          type="checkbox"
          aria-label={t("hc.nonlinear")}
          checked={nonlinear}
          onChange={(e) => {
            const on = e.target.checked;
            setNonlinear(on);
            if (!on) {
              setContinueFrom("");
              setPdelta(false);
            }
          }}
        />{" "}
        {t("hc.nonlinear")}
      </label>
      <label className="row" title={!nonlinear ? t("hc.linearRestTip") : undefined}>
        <span>{t("hc.continueFrom")}</span>
        <select
          aria-label={t("hc.continueFrom")}
          value={nonlinear ? continueFrom : ""}
          disabled={!nonlinear}
          title={!nonlinear ? t("hc.linearRestTip") : undefined}
          onChange={(e) => {
            const v = e.target.value;
            setContinueFrom(v);
            if (!v && !modelHasPDeltaLoads) setPdelta(false);
          }}
        >
          <option value="">{t("hc.fromRest")}</option>
          {startOptions.map((x) => (
            <option key={x} value={x}>
              {x}
            </option>
          ))}
        </select>
      </label>
      {nonlinear && continueFrom && <p className="hint note">{t("lc.resultsWithPrior")}</p>}
      {startsFromHistory ? (
        <>
          <p className="hint">{t("hc.pdeltaFromHistory", { name: continuedHistory.id })}</p>
          <label className="row">
            <span>{t("hc.firstValue")}</span>
            <select
              aria-label={t("hc.firstValue")}
              value={firstValue}
              onChange={(e) => setFirstValue(e.target.value as "balanced" | "applied")}
            >
              <option value="balanced">{t("hc.firstValueBalanced")}</option>
              <option value="applied">{t("hc.firstValueApplied")}</option>
            </select>
          </label>
          <p className="hint">{t("hc.firstValueHint")}</p>
        </>
      ) : (
        <>
          {(() => {
            const pdeltaEnabled = nonlinear && (!!continueFrom || modelHasPDeltaLoads);
            const pdeltaLabel = continueFrom ? t("hc.pdelta") : t("hc.pdeltaFromLoads");
            const pdeltaTip = !nonlinear ? t("hc.pdeltaLinearTip") : !continueFrom && !modelHasPDeltaLoads ? t("hc.pdeltaNoLoadsTip") : undefined;
            return (
              <label className={pdeltaEnabled ? "check" : "check disabled"} title={pdeltaTip}>
                <input
                  type="checkbox"
                  aria-label={pdeltaLabel}
                  checked={pdeltaEnabled && pdelta}
                  disabled={!pdeltaEnabled}
                  title={pdeltaTip}
                  onChange={(e) => setPdelta(e.target.checked)}
                />{" "}
                {pdeltaLabel}
              </label>
            );
          })()}
          <p className="hint">{t("hc.pdeltaHint")}</p>
        </>
      )}

      <HistoryLoadsEditor model={model} rows={rows} setRows={setRows} />
      <HistoryStepsEditor model={model} loads={loadsNow} count={count} setCount={setCount} dt={dt} setDt={setDt} />

      <h4>{t("hc.integration")}</h4>
      <label className="row">
        <span>{t("hc.integration")}</span>
        <select aria-label={t("hc.integration")} value={integMethod} onChange={(e) => setIntegMethod(e.target.value as "newmark" | "hht")}>
          <option value="newmark">{t("hc.methodNewmark")}</option>
          <option value="hht">{t("hc.methodHht")}</option>
        </select>
      </label>
      {integMethod === "newmark" ? (
        <div className="row">
          <NumberField label={t("hc.gamma")} value={gamma} onChange={setGamma} width={70} />
          <NumberField label={t("hc.beta")} value={beta} onChange={setBeta} width={70} />
        </div>
      ) : (
        <div className="row">
          <NumberField label={t("hc.alpha")} value={alpha} onChange={setAlpha} width={70} />
          <NumberField label={t("hc.gamma")} value={hhtGamma !== null ? inputNumber(hhtGamma) : ""} onChange={() => {}} disabled width={70} />
          <NumberField label={t("hc.beta")} value={hhtBeta !== null ? inputNumber(hhtBeta) : ""} onChange={() => {}} disabled width={70} />
        </div>
      )}

      <h4>{t("hc.substeps")}</h4>
      <div className="row">
        <NumberField label={t("hc.substepMax")} value={substepMax} onChange={setSubstepMax} unit="s" width={80} placeholder={dt} />
        <NumberField label={t("hc.substepMin")} value={substepMin} onChange={setSubstepMin} unit="s" width={80} placeholder={substepMinPlaceholder} />
      </div>
      <p className="hint">{t("hc.substepsHint")}</p>

      <NumberField label={t("hc.tolerance")} value={tolerance} onChange={setTolerance} width={90} placeholder="1e-5" />
      {nonlinear && (
        <fieldset className="nl-group" aria-label={t("hc.solutionControl")}>
          <legend>{t("hc.solutionControl")}</legend>
          <label className="row">
            <span>{t("hc.factor")}</span>
            <select aria-label={t("hc.factor")} value={factor} onChange={(e) => setFactor(e.target.value as "" | FactorPolicy)}>
              <option value="">{t("hc.factorDefault")}</option>
              <option value="exact">{t("hc.factorExact")}</option>
              <option value="kept">{t("hc.factorKept")}</option>
            </select>
          </label>
          <div className="row">
            <NumberField label={t("hc.iterNewton")} value={iterNewton} onChange={setIterNewton} width={60} placeholder="40" />
            <NumberField
              label={t("hc.iterStall")}
              value={iterStallOff ? "" : iterStall}
              onChange={setIterStall}
              disabled={iterStallOff}
              width={60}
              placeholder={t("hc.off")}
            />
            <label className="check">
              <input
                type="checkbox"
                aria-label={t("hc.iterStallOff")}
                checked={iterStallOff}
                onChange={(e) => setIterStallOff(e.target.checked)}
              />{" "}
              {t("hc.off")}
            </label>
          </div>
          <div className="row">
            <NumberField label={t("hc.lsTrials")} value={lsTrials} onChange={setLsTrials} width={60} placeholder="38" />
            <NumberField
              label={t("hc.lsTolerance")}
              value={lsTol}
              onChange={setLsTol}
              width={70}
              placeholder="0.1"
            />
          </div>
          <label className="row">
            <span>{t("hc.onNoBalance")}</span>
            <select aria-label={t("hc.onNoBalance")} value={noBalKind} onChange={(e) => setNoBalKind(e.target.value as "" | "stop" | "carry")}>
              <option value="">{t("hc.noBalDefault")}</option>
              <option value="stop">{t("hc.noBalStop")}</option>
              <option value="carry">{t("hc.noBalCarry")}</option>
            </select>
          </label>
          {noBalKind === "carry" && (
            <div className="row">
              <NumberField label={t("hc.noBalLimit")} value={noBalLimit} onChange={setNoBalLimit} width={75} placeholder="0.01" />
              <NumberField label={t("hc.noBalInARow")} value={noBalInARow} onChange={setNoBalInARow} width={60} placeholder="20" />
            </div>
          )}
        </fieldset>
      )}
      <label className="row">
        <span>{t("hc.massSource")}</span>
        <select aria-label={t("hc.massSource")} value={massSource} onChange={(e) => setMassSource(e.target.value)}>
          <option value="">{t("hc.massSourceDefault")}</option>
          {msOptions.map((x) => (
            <option key={x} value={x}>
              {x}
            </option>
          ))}
        </select>
      </label>

      <h4>{t("hc.dampingKind")}</h4>
      <fieldset className="nl-group" aria-label={t("hc.rayleigh")}>
        <legend>{t("hc.rayleigh")}</legend>
        <label className="row">
          <span>{t("hc.rayleigh")}</span>
          <select
            aria-label={t("hc.rayleigh")}
            value={rayleighKind}
            onChange={(e) => {
              const next = e.target.value as RayleighKind;
              setRayleighKind(next);
              if (next === "periodRatios" && !modal && modalOptions.length > 0) setModal(modalOptions[0]);
            }}
          >
            <option value="none">{t("hc.rayleighNone")}</option>
            {(["coefficients", "twoPeriods", "periodRatios", "twoFrequencies"] as const).map((k) => (
              <option key={k} value={k}>
                {t(`hc.damp.${k}` as Key)}
              </option>
            ))}
          </select>
        </label>
        {rayleighKind !== "none" && rayleighKind !== "periodRatios" && <ProportionalDampingFields kind={rayleighKind} state={rayleighProp} setState={setRayleighProp} />}
        {rayleighKind === "periodRatios" && (
          <>
            <div className="row">
              <NumberField label={t("hc.periodRatio1")} value={rayleighProp.at1} onChange={(v) => setRayleighProp({ ...rayleighProp, at1: v })} width={60} />
              <NumberField label={t("hc.ratio1")} value={rayleighProp.r1} onChange={(v) => setRayleighProp({ ...rayleighProp, r1: v })} width={60} />
              <NumberField label={t("hc.periodRatio2")} value={rayleighProp.at2} onChange={(v) => setRayleighProp({ ...rayleighProp, at2: v })} width={60} />
              <NumberField label={t("hc.ratio2")} value={rayleighProp.r2} onChange={(v) => setRayleighProp({ ...rayleighProp, r2: v })} width={60} />
            </div>
            <div className="row">
              <NumberField label={t("hc.rayleighMode")} value={rayleighMode} onChange={setRayleighMode} width={60} placeholder="1" />
              <label className="row">
                <span>{t("hc.rayleighModal")}</span>
                <select aria-label={t("hc.rayleighModal")} value={modal} onChange={(e) => setModal(e.target.value)}>
                  <option value="">{t("hc.modalNone")}</option>
                  {modalOptions.map((x) => (
                    <option key={x} value={x}>
                      {x}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {computedPeriods && (
              <p className="hint note" data-testid="rayleigh-computed-periods">
                {t("hc.periodRatiosComputed", {
                  mode: String(computedPeriods.mode),
                  period: inputNumber(computedPeriods.period),
                  t1: inputNumber(computedPeriods.t1),
                  t2: inputNumber(computedPeriods.t2),
                })}
              </p>
            )}
          </>
        )}
        {rayleighKind !== "none" && nonlinear && hasWallFibers && (
          <label className="row">
            <span>{t("hc.fiberDamping")}</span>
            <select aria-label={t("hc.fiberDamping")} value={fiberDamping} onChange={(e) => setFiberDamping(e.target.value as "" | "initial" | "tangent")}>
              <option value="">{t("hc.fiberDefault")}</option>
              <option value="initial">{t("hc.fiberInitial")}</option>
              <option value="tangent">{t("hc.fiberTangent")}</option>
            </select>
          </label>
        )}
        {hingeDampVisible && (
          <>
            <label className="row">
              <span>{t("hc.hingeDamping")}</span>
              <select aria-label={t("hc.hingeDamping")} value={hingeDamping} onChange={(e) => setHingeDamping(e.target.value as "undamped" | "initial" | "member")}>
                <option value="undamped">{t("hc.hingeUndamped")}</option>
                <option value="initial">{t("hc.hingeInitial")}</option>
                <option value="member">{t("hc.hingeMember")}</option>
              </select>
            </label>
            <p className="hint">{t("hc.hingeDampingHint")}</p>
          </>
        )}
        <p className="hint">{t("hc.rayleighHint")}</p>
      </fieldset>

      <fieldset className="nl-group" aria-label={t("hc.modalDampingUse")}>
        <legend>{t("hc.modalDampingUse")}</legend>
        <label className="check">
          <input type="checkbox" aria-label={t("hc.modalDampingUse")} checked={useModalDamp} onChange={(e) => setUseModalDamp(e.target.checked)} /> {t("hc.modalDampingUse")}
        </label>
        {useModalDamp && (
          <>
            <label className="row">
              <span>{t("hc.modal")}</span>
              <select aria-label={t("hc.modal")} value={modal} onChange={(e) => setModal(e.target.value)}>
                <option value="">{t("hc.modalFirst")}</option>
                {modalOptions.map((x) => (
                  <option key={x} value={x}>
                    {x}
                  </option>
                ))}
              </select>
            </label>
            <ModalDampingEditor state={modalDampState} setState={setModalDampState} showMaxFrequency />
          </>
        )}
      </fieldset>

      <h4>{t("hc.envelopes")}</h4>
      <div className="row checks">
        {ENVELOPE_KINDS.map((k) => (
          <label key={k} className="check">
            <input type="checkbox" aria-label={t(`hc.env.${k}` as Key)} checked={envelopes.includes(k)} onChange={(e) => toggleEnvelope(k, e.target.checked)} /> {t(`hc.env.${k}` as Key)}
          </label>
        ))}
      </div>
      <p className="hint">{t("hc.envelopesHint")}</p>
      <HistorySnapshotsEditor monitors={monitors} peaks={peaks} setPeaks={setPeaks} times={times} setTimes={setTimes} />
      <p className="hint">{t("hc.directHint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {c ? t("dlg.apply") : t("dlg.add")}
        </button>
        {c && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("historyCase.delete", { id: c.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Pure builder behind BucklingCaseForm's Apply button. */
export function buildBucklingCaseSpec(input: {
  id: string;
  rows: { pattern: string; scale: string }[];
  modes: string;
  stiffness: string;
}): { ok: true; spec: BucklingCase } | { ok: false; error: string } {
  const loads: BucklingCase["loads"] = [];
  for (const r of input.rows) {
    const s = parseNumber(r.scale);
    if (s === null) return { ok: false, error: t("err.caseScale") };
    loads.push({ pattern: r.pattern, scale: s });
  }
  const n = parseNumber(input.modes);
  const bc: BucklingCase = {
    id: input.id,
    loads,
    modes: n ?? NaN,
    ...(input.stiffness === UNSTRESSED ? { stiffness: "unstressed" as const } : input.stiffness ? { stiffness_from: input.stiffness } : {}),
  };
  return { ok: true, spec: bc };
}

/** A buckling case in Define > Load Cases. */
export function BucklingCaseForm({ bucklingCase: c, onSaved, typeSelect }: { bucklingCase?: BucklingCase; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const patterns = model.load_patterns.map((p) => p.id);
  const [id, setId] = useState(c?.id ?? "");
  const [rows, setRows] = useState<{ pattern: string; scale: string }[]>(() => (c ? c.loads.map((l) => ({ pattern: l.pattern, scale: inputNumber(l.scale) })) : patterns.length ? [{ pattern: patterns[0], scale: "1" }] : []));
  const [modes, setModes] = useState(String(c?.modes ?? 6));
  const [stiffness, setStiffness] = useState(c?.stiffness === "unstressed" ? UNSTRESSED : (c?.stiffness_from ?? ""));
  const [error, setError] = useState("");
  const ends = [...new Set([...stiffnessCases(model, null), ...(c?.stiffness_from ? [c.stiffness_from] : [])])];
  const save = () => {
    const built = buildBucklingCaseSpec({ id, rows, modes, stiffness });
    if (!built.ok) return setError(built.error);
    if (runInForm(() => runCommand("bucklingCase.set", { oldId: c?.id ?? null, bucklingCase: built.spec }), setError)) onSaved(id.trim());
  };
  return (
    <div className="define-form combo-form">
      <h4>{c ? t("df.loadCase", { id: c.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      {rows.map((r, i) => (
        <div key={i} className="row">
          <select aria-label={`${t("lc.pattern")} ${i + 1}`} value={r.pattern} onChange={(e) => setRows(rows.map((x, k) => (k === i ? { ...x, pattern: e.target.value } : x)))}>
            {patterns.map((p) => (
              <option key={p}>{p}</option>
            ))}
          </select>
          <NumberField label={`${t("df.comboScale")} ${i + 1}`} value={r.scale} onChange={(v) => setRows(rows.map((x, k) => (k === i ? { ...x, scale: v } : x)))} width={70} />
          <button onClick={() => setRows(rows.filter((_, k) => k !== i))}>✕</button>
        </div>
      ))}
      <button disabled={!patterns.length} onClick={() => setRows([...rows, { pattern: patterns[0], scale: "1" }])}>
        {t("df.comboAddRow")}
      </button>
      <NumberField label={t("bk.modes")} value={modes} onChange={setModes} width={60} />
      <label className="row">
        <span>{t("lc.stiffnessFrom")}</span>
        <select aria-label={t("lc.stiffnessFrom")} value={stiffness} onChange={(e) => setStiffness(e.target.value)}>
          <option value="">{t("lc.stiffnessModel")}</option>
          <option value={UNSTRESSED}>{t("lc.stiffnessUnstressed")}</option>
          {ends.map((x) => {
            const isCracked = model.load_cases.some((lc) => lc.id === x && !!lc.cracked);
            return (
              <option key={x} value={x}>
                {isCracked ? t("lc.stiffnessCracked", { id: x }) : t("lc.stiffnessEnd", { id: x })}
              </option>
            );
          })}
        </select>
      </label>
      {stiffness && stiffness !== UNSTRESSED && isStagedCase(model.load_cases.find((lc) => lc.id === stiffness)) && (
        <p className="hint note">{t("lc.stiffnessStagedHint", { id: stiffness })}</p>
      )}
      <p className="hint">{t("lc.stiffnessCrackedHint")}</p>
      <p className="hint">{t("bk.hint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {c ? t("dlg.apply") : t("dlg.add")}
        </button>
        {c && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("bucklingCase.delete", { id: c.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}
