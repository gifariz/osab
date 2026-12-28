// Define > Load Patterns (name, type, self-weight multiplier, a Wind pattern's user wind loads) and
// Define > Load Cases (rows of load pattern and scale factor).

import { useState, type ReactNode } from "react";

import { t, type Key } from "../../i18n";
import { runCommand, runCommandOut } from "../../commands/registry";
import { continuableCases, stiffnessCases, withStories, type LoadCaseSpec, type WindSettings } from "../../model/ops";
import { CRACKED_DEFAULTS, PATTERN_TYPES, type Id, type LoadCase, type LoadPattern, type Model, type PatternType, type WindLoad } from "../../model/types";
import { inputNumber } from "../../units/numbers";
import { useStore, type LoadTypes } from "../../state/store";

const LOAD_TYPES: LoadTypes[] = ["all", "point", "frame", "area"];
import { useUnits } from "../../units/useUnits";
import type { Quantity } from "../../units/units";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";
import { isStagedCase } from "../../model/stages";
import { StageCaseForm } from "./StageCaseForm";
import {
  NonlinearSolutionControls,
  hasFiberWalls,
  initialNonlinearControlState,
  initialNonlinearEvents,
  parseNonlinearControlState,
} from "./NonlinearSolutionControls";
import { PushoverFields, readPushover, usePushoverState } from "./PushoverFields";
import { runInForm } from "./runInForm";
import { SpectrumCaseForm } from "./SpectrumDialogs";
import { ModalCaseForm, UNSTRESSED } from "./CaseSetForms";
import { isModal, modalCases } from "../../model/caseSet";
import { AutoLateralForm } from "./AutoLateralForms";
import { backend } from "../../ipc/backend";
import { BucklingCaseForm, DirectHistoryCaseForm, HistoryCaseForm } from "./HistoryCaseForms";

const close = () => useStore.getState().openDialog(null);

export function LoadPatternsDialog() {
  const model = useStore((s) => s.model);
  const [selected, setSelected] = useState<string | null>(() => initialItem(model.load_patterns));
  const current = model.load_patterns.find((p) => p.id === selected);
  return (
    <Dialog title={t("lp.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("lp.list")} items={model.load_patterns.map((p) => p.id)} selected={selected} onSelect={setSelected} />
        <PatternForm key={selected ?? "(new)"} pattern={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

function PatternForm({ pattern, onSaved }: { pattern?: LoadPattern; onSaved(id: string | null): void }) {
  const [name, setName] = useState(pattern?.id ?? "");
  const [type, setType] = useState<PatternType>(pattern?.type ?? "dead");
  const [multiplier, setMultiplier] = useState(inputNumber(pattern?.self_weight ?? 0));
  const save = () => {
    const sw = parseNumber(multiplier, true);
    if (sw === null) return useStore.getState().notify(t("err.selfWeightNumber"), "error");
    if (runCommand("loadPattern.set", { oldId: pattern?.id ?? null, pattern: { id: name, type, self_weight: sw } })) onSaved(name.trim());
  };
  const copy = () => {
    if (!pattern) return;
    const done = runCommandOut("definition.copy", { kind: "pattern", id: pattern.id });
    if (done) onSaved(done.out);
  };
  return (
    <div className="define-form">
      <h4>{pattern ? t("lp.pattern", { id: pattern.id }) : t("lp.new")}</h4>
      <NumberField label={t("dlg.name")} value={name} onChange={setName} width={140} />
      <label className="row">
        <span>{t("lp.type")}</span>
        <select aria-label={t("lp.type")} value={type} onChange={(e) => setType(e.target.value as PatternType)} style={{ width: 180 }}>
          {PATTERN_TYPES.map((k) => (
            <option key={k} value={k}>
              {t(`lp.type.${k}` as Key)}
            </option>
          ))}
        </select>
      </label>
      <NumberField label={t("df.selfWeight")} value={multiplier} onChange={setMultiplier} width={80} />
      <p className="hint">{t("lp.hint")}</p>
      <p className="hint">{t("df.selfWeightHint")}</p>
      <div className="buttons">
        <button className="primary" onClick={save}>
          {pattern ? t("dlg.apply") : t("dlg.add")}
        </button>
        {pattern && <button onClick={copy}>{t("ex.copy")}</button>}
        {pattern && (
          <button
            onClick={() => {
              if (runCommand("loadPattern.delete", { id: pattern.id })) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
      {pattern && (pattern.type === "wind" || pattern.type === "seismic") && (
        <AutoLateralForm key={`${pattern.id}|${pattern.type}`} pattern={pattern} user={<WindLoadsForm key={pattern.id} pattern={pattern} />} />
      )}
    </div>
  );
}

/** A user wind load row as typed (values in display units). */
interface WindRow {
  story: string;
  diaphragm: string;
  fx: string;
  fy: string;
  mz: string;
  x: string;
  y: string;
  set: string;
  ecc: string;
}

const WIND_VALUES: { key: "fx" | "fy" | "mz" | "x" | "y"; label: Key; q: Quantity }[] = [
  { key: "fx", label: "lp.fx", q: "force" },
  { key: "fy", label: "lp.fy", q: "force" },
  { key: "mz", label: "lp.mz", q: "moment" },
  { key: "x", label: "lp.x", q: "distance" },
  { key: "y", label: "lp.y", q: "distance" },
];

/** The user loads of a Wind or Seismic pattern: story forces per story and diaphragm at a point. */
function WindLoadsForm({ pattern }: { pattern: LoadPattern }) {
  const model = useStore((s) => s.model);
  const seismic = pattern.type === "seismic";
  const u = useUnits();
  const stories = (withStories(model).stories ?? []).slice(1).map((s) => s.id);
  const dias = (model.diaphragms ?? []).map((d) => d.id);
  const rowOf = (w: WindLoad): WindRow => ({
    story: w.story,
    diaphragm: w.diaphragm,
    fx: u.show(w.fx ?? 0, "force"),
    fy: u.show(w.fy ?? 0, "force"),
    mz: u.show(w.mz ?? 0, "moment"),
    x: u.show(w.x, "distance"),
    y: u.show(w.y, "distance"),
    set: String(w.set ?? 1),
    ecc: w.ecc_ratio ? inputNumber(w.ecc_ratio) : "",
  });
  const blank = (): WindRow => ({ story: stories[stories.length - 1] ?? "", diaphragm: dias[0] ?? "", fx: "0", fy: "0", mz: "0", x: "0", y: "0", set: "1", ecc: "" });
  const [rows, setRows] = useState<WindRow[]>(() => (pattern.wind_loads ?? []).map(rowOf));
  const [point, setPoint] = useState<"centre-of-mass" | "coordinates">(pattern.wind_point ?? "centre-of-mass");
  const [semi, setSemi] = useState<"floor" | NonNullable<LoadPattern["wind_semi_rigid"]>>(pattern.wind_semi_rigid ?? "floor");
  const atCentre = point === "centre-of-mass";
  const [paste, setPaste] = useState("");
  const [error, setError] = useState("");
  const setRow = (i: number, patch: Partial<WindRow>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const save = () => {
    const out: WindLoad[] = [];
    for (const r of rows) {
      const v: Partial<Record<(typeof WIND_VALUES)[number]["key"], number>> = {};
      for (const c of WIND_VALUES) {
        const x = u.read(r[c.key], c.q, true);
        if (x === null) return setError(t("err.windNumbers"));
        v[c.key] = x;
      }
      const set = parseNumber(r.set, true);
      const ecc = parseNumber(r.ecc, true);
      if (set === null || ecc === null) return setError(t("err.windNumbers"));
      out.push({ story: r.story, diaphragm: r.diaphragm, fx: v.fx, fy: v.fy, mz: v.mz, x: v.x!, y: v.y!, ...(set && set !== 1 ? { set } : {}), ...(seismic && ecc ? { ecc_ratio: ecc } : {}) });
    }
    const settings: WindSettings = {
      ...(point === "coordinates" ? { wind_point: "coordinates" as const } : {}),
      ...(semi !== "floor" ? { wind_semi_rigid: semi } : {}),
    };
    if (runCommand("loadPattern.windLoads", { pattern: pattern.id, rows: out, settings })) setError("");
  };
  // Rows pasted from a spreadsheet: story, diaphragm, Fx, Fy, Mz, X, Y per line (tabs, commas or spaces).
  const readPaste = () => {
    const lines = paste.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const add: WindRow[] = [];
    for (const l of lines) {
      const p = l.split(/[\t,;]+|\s+/).filter(Boolean);
      if (p.length !== 7) return setError(t("lp.pasteBad", { line: l }));
      add.push({ story: p[0], diaphragm: p[1], fx: p[2], fy: p[3], mz: p[4], x: p[5], y: p[6], set: "1", ecc: "" });
    }
    setRows([...rows, ...add]);
    setPaste("");
    setError("");
  };
  return (
    <div className="wind-loads">
      <h4>{t("lp.windTitle")}</h4>
      <p className="hint">{t("lp.windHint")}</p>
      <label className="row">
        <span>{t("lp.windPoint")}</span>
        <select aria-label={t("lp.windPoint")} value={point} onChange={(e) => setPoint(e.target.value as typeof point)} style={{ width: 260 }}>
          <option value="centre-of-mass">{t("lp.windPoint.centre-of-mass")}</option>
          <option value="coordinates">{t("lp.windPoint.coordinates")}</option>
        </select>
      </label>
      <label className="row">
        <span>{t("lp.windSemi")}</span>
        <select aria-label={t("lp.windSemi")} value={semi} onChange={(e) => setSemi(e.target.value as typeof semi)} style={{ width: 360 }}>
          <option value="floor">{t("lp.windSemi.floor")}</option>
          <option value="mass">{t("lp.windSemi.mass")}</option>
          <option value="nearest-joint">{t("lp.windSemi.nearest-joint")}</option>
          <option value="mass-moments">{t("lp.windSemi.mass-moments")}</option>
        </select>
      </label>
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("lp.story")}</th>
            <th>{t("lp.diaphragm")}</th>
            {WIND_VALUES.map((c) => (
              <th key={c.key}>
                {t(c.label)} ({u.label(c.q)})
              </th>
            ))}
            <th>{t("lp.set")}</th>
            {seismic && <th>{t("lp.eccRatio")}</th>}
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                <select aria-label={`${t("lp.story")} ${i + 1}`} value={r.story} onChange={(e) => setRow(i, { story: e.target.value })}>
                  {[...new Set([...stories, r.story])].map((s) => (
                    <option key={s} value={s}>
                      {s}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <select aria-label={`${t("lp.diaphragm")} ${i + 1}`} value={r.diaphragm} onChange={(e) => setRow(i, { diaphragm: e.target.value })}>
                  {[...new Set([...dias, r.diaphragm])].map((s) => (
                    <option key={s} value={s}>
                      {s}
                    </option>
                  ))}
                </select>
              </td>
              {WIND_VALUES.map((c) => (
                <td key={c.key}>
                  <input
                    aria-label={`${t(c.label)} ${i + 1}`}
                    value={r[c.key]}
                    onChange={(e) => setRow(i, { [c.key]: e.target.value })}
                    disabled={atCentre && (c.key === "x" || c.key === "y")}
                    title={atCentre && (c.key === "x" || c.key === "y") ? t("lp.xyUnused") : undefined}
                    style={{ width: 64 }}
                  />
                </td>
              ))}
              <td>
                <input aria-label={`${t("lp.set")} ${i + 1}`} value={r.set} onChange={(e) => setRow(i, { set: e.target.value })} style={{ width: 36 }} />
              </td>
              {seismic && (
                <td>
                  <input aria-label={`${t("lp.eccRatio")} ${i + 1}`} value={r.ecc} onChange={(e) => setRow(i, { ecc: e.target.value })} style={{ width: 48 }} />
                </td>
              )}
              <td>
                <button aria-label={t("df.comboRemoveRow", { n: i + 1 })} onClick={() => setRows(rows.filter((_, k) => k !== i))}>
                  ✕
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="buttons">
        <button onClick={() => setRows([...rows, blank()])} disabled={!stories.length || !dias.length}>
          {t("df.comboAddRow")}
        </button>
      </div>
      <label className="row">
        <span>{t("lp.paste")}</span>
        <textarea aria-label={t("lp.paste")} rows={3} cols={40} value={paste} onChange={(e) => setPaste(e.target.value)} />
      </label>
      <div className="buttons">
        <button onClick={readPaste} disabled={!paste.trim()}>
          {t("lp.pasteRead")}
        </button>
        <button className="primary" onClick={save}>
          {t("lp.windApply")}
        </button>
      </div>
      {error && <p className="error">{error}</p>}
    </div>
  );
}

/** Define > Load Cases: every case type's cases in one list; a new case's type is chosen in the form. */
export function LoadCasesDialog() {
  const model = useStore((s) => s.model);
  const all = [...model.load_cases, ...modalCases(model), ...(model.spectrum_cases ?? []), ...(model.history_cases ?? []), ...(model.buckling_cases ?? [])];
  const [selected, setSelected] = useState<string | null>(() => initialItem(all));
  const [newType, setNewType] = useState<CaseTypeKey>("static");
  const [switchedHistory, setSwitchedHistory] = useState<{ id: string; to: "history" | "direct" } | null>(null);
  const selectCase = (id: string | null) => {
    setSelected(id);
    setSwitchedHistory(null);
  };
  const typeSelect = (
    <label className="row">
      <span>{t("lc.caseType")}</span>
      <select aria-label={t("lc.caseType")} value={newType} onChange={(e) => setNewType(e.target.value as CaseTypeKey)}>
        {CASE_TYPES.map((k) => (
          <option key={k.key} value={k.key}>
            {t(k.label)}
          </option>
        ))}
      </select>
    </label>
  );
  const owned = caseTypeOf(model, selected, newType);
  const isSavedHistory = selected !== null && (owned.key === "history" || owned.key === "direct");
  const activeKey: CaseTypeKey = isSavedHistory && switchedHistory?.id === selected ? switchedHistory.to : owned.key;
  const activeType = CASE_TYPES.find((k) => k.key === activeKey) ?? owned;
  const savedHistoryTypeSelect = isSavedHistory ? (
    <label className="row">
      <span>{t("lc.caseType")}</span>
      <select
        aria-label={t("lc.caseType")}
        value={activeKey}
        onChange={async (e) => {
          const next = e.target.value as "history" | "direct";
          if (next === activeKey) return;
          if (await backend.confirm(t("hc.switchTypeAsk"), t("hc.switchTypeTitle"))) {
            setSwitchedHistory(next === owned.key ? null : { id: selected, to: next });
          }
        }}
      >
        <option value="history">{t("lc.type.history")}</option>
        <option value="direct">{t("lc.typeDirect")}</option>
      </select>
    </label>
  ) : null;
  const key = `${selected ?? "(new)"}|${selected === null ? newType : activeKey}`;
  return (
    <Dialog title={t("df.loadCases")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("df.loadCasesList")} items={all.map((c) => c.id)} selected={selected} onSelect={selectCase} />
        {activeType.form({
          model,
          id: selected,
          formKey: key,
          onSaved: selectCase,
          typeSelect: selected === null ? typeSelect : (savedHistoryTypeSelect ?? <CaseType type={owned} />),
        })}
      </div>
    </Dialog>
  );
}

/** The case types, in the order a new case offers them. */
export type CaseTypeKey = "static" | "nonlinear" | "stages" | "modal" | "spectrum" | "history" | "direct" | "buckling";

/** What the Load Cases dialog knows of a case type: which cases are its own and the form that edits one. */
export interface CaseType {
  key: CaseTypeKey;
  label: Key;
  /** Whether the model's case `id` is of this type. */
  owns(m: Model, id: Id): boolean;
  /** The form for the case `id` (null: a new case); `typeSelect` is its type row. */
  form(p: { model: Model; id: Id | null; formKey: string; onSaved(id: Id | null): void; typeSelect: ReactNode }): ReactNode;
}

const staticCase = (m: Model, id: Id | null) => m.load_cases.find((c) => c.id === id);

/** The table of case types: a new type adds a row (its label key, what it owns, its form). */
export const CASE_TYPES: readonly CaseType[] = [
  {
    key: "static",
    label: "lc.type.static",
    owns: (m, id) => {
      const c = staticCase(m, id);
      return c !== undefined && c.nonlinear === undefined;
    },
    form: ({ model, id, formKey, onSaved, typeSelect }) => <CaseForm key={formKey} loadCase={staticCase(model, id)} nonlinear={false} onSaved={onSaved} typeSelect={typeSelect} />,
  },
  {
    key: "nonlinear",
    label: "lc.type.nonlinear",
    owns: (m, id) => {
      const c = staticCase(m, id);
      return c?.nonlinear !== undefined && !isStagedCase(c);
    },
    form: ({ model, id, formKey, onSaved, typeSelect }) => <CaseForm key={formKey} loadCase={staticCase(model, id)} nonlinear onSaved={onSaved} typeSelect={typeSelect} />,
  },
  {
    key: "stages",
    label: "lc.type.stages",
    owns: (m, id) => isStagedCase(staticCase(m, id)),
    form: ({ model, id, formKey, onSaved, typeSelect }) => <StageCaseForm key={formKey} loadCase={staticCase(model, id)} onSaved={onSaved} typeSelect={typeSelect} />,
  },
  {
    key: "modal",
    label: "lc.type.modal",
    owns: (m, id) => id !== null && isModal(m, id),
    form: ({ model, id, formKey, onSaved, typeSelect }) => (
      <ModalCaseForm key={formKey} modalCase={modalCases(model).find((c) => c.id === id)} onSaved={onSaved} typeSelect={typeSelect} />
    ),
  },
  {
    key: "spectrum",
    label: "lc.type.spectrum",
    owns: (m, id) => (m.spectrum_cases ?? []).some((c) => c.id === id),
    form: ({ model, id, formKey, onSaved, typeSelect }) => (
      <SpectrumCaseForm key={formKey} spectrumCase={(model.spectrum_cases ?? []).find((c) => c.id === id)} onSaved={onSaved} typeSelect={typeSelect} />
    ),
  },
  {
    key: "history",
    label: "lc.type.history",
    owns: (m, id) => (m.history_cases ?? []).some((c) => c.id === id && c.type !== "direct"),
    form: ({ model, id, formKey, onSaved, typeSelect }) => (
      <HistoryCaseForm key={formKey} historyCase={(model.history_cases ?? []).find((c) => c.id === id)} onSaved={onSaved} typeSelect={typeSelect} />
    ),
  },
  {
    key: "direct",
    label: "lc.typeDirect",
    owns: (m, id) => (m.history_cases ?? []).some((c) => c.id === id && c.type === "direct"),
    form: ({ model, id, formKey, onSaved, typeSelect }) => (
      <DirectHistoryCaseForm key={formKey} historyCase={(model.history_cases ?? []).find((c) => c.id === id)} onSaved={onSaved} typeSelect={typeSelect} />
    ),
  },
  {
    key: "buckling",
    label: "lc.type.buckling",
    owns: (m, id) => (m.buckling_cases ?? []).some((c) => c.id === id),
    form: ({ model, id, formKey, onSaved, typeSelect }) => (
      <BucklingCaseForm key={formKey} bucklingCase={(model.buckling_cases ?? []).find((c) => c.id === id)} onSaved={onSaved} typeSelect={typeSelect} />
    ),
  },
];

/** The type of the selected case, or the chosen type of a new one (`selected` null); a name not found shows a new static form. */
export function caseTypeOf(m: Model, selected: Id | null, newType: CaseTypeKey): CaseType {
  if (selected === null) return CASE_TYPES.find((k) => k.key === newType) ?? CASE_TYPES[0];
  return CASE_TYPES.find((k) => k.owns(m, selected)) ?? CASE_TYPES[0];
}

/** The type of an existing case (it cannot change). */
function CaseType({ type }: { type: CaseType }) {
  return (
    <p className="row">
      <span>{t("lc.caseType")}</span>
      <span>{t(type.label)}</span>
    </p>
  );
}


interface CaseRow {
  pattern: string;
  scale: string;
}

export { hasFiberWalls, initialNonlinearEvents };

export function stiffnessOptionLabel(model: Model, id: Id): string {
  const c = model.load_cases.find((x) => x.id === id);
  return c?.cracked ? t("lc.stiffnessCracked", { id }) : t("lc.stiffnessEnd", { id });
}

export interface LoadCaseFormState {
  id: string;
  rows: CaseRow[];
  cracked: boolean;
  tolerance: string;
  iterations: string;
  start: string;
  geometry: string;
  nlCtrl: ReturnType<typeof initialNonlinearControlState>;
  stiffnessFrom: string;
  push: ReturnType<typeof usePushoverState>[0];
}

export function initialCaseGeometry(loadCase?: LoadCase): "none" | "p-delta" | "large" {
  const g = loadCase?.nonlinear?.geometry;
  return g === "p-delta" || g === "large" ? g : "none";
}

export function buildLoadCaseSpec(
  model: Model,
  nonlinear: boolean,
  state: LoadCaseFormState,
  readUnit: (text: string, q: Parameters<ReturnType<typeof useUnits>["read"]>[1]) => number | null,
  existing?: LoadCase,
): { ok: true; spec: LoadCaseSpec } | { ok: false; error: string } {
  const loads: LoadCase["loads"] = [];
  for (const r of state.rows) {
    const s = parseNumber(r.scale);
    if (s === null) return { ok: false, error: t("err.caseScale") };
    loads.push({ pattern: r.pattern, scale: s });
  }
  const steps = nonlinear ? readPushover(model, state.push, readUnit) : {};
  if (typeof steps === "string") return { ok: false, error: steps };
  let nlBlock: LoadCaseSpec["nonlinear"] = null;
  if (nonlinear) {
    const parsedCtrl = parseNonlinearControlState(state.nlCtrl);
    if (!parsedCtrl.ok) return { ok: false, error: parsedCtrl.error };
    nlBlock = {
      ...(existing?.nonlinear ?? {}),
      continue_from: state.start || undefined,
      geometry: state.geometry === "p-delta" || state.geometry === "large" ? state.geometry : undefined,
      control: undefined,
      save: undefined,
      ...steps,
      events: parsedCtrl.events,
      tolerance: parsedCtrl.tolerance,
      iterations: parsedCtrl.iterations,
    };
  }
  const c: LoadCaseSpec = nonlinear
    ? { id: state.id, loads, nonlinear: nlBlock, stiffness_from: null, stiffness: null }
    : {
        id: state.id,
        loads,
        nonlinear: null,
        stiffness_from: state.stiffnessFrom && state.stiffnessFrom !== UNSTRESSED ? state.stiffnessFrom : null,
        stiffness: state.stiffnessFrom === UNSTRESSED ? "unstressed" : null,
      };
  if (state.cracked && !nonlinear) {
    const [tol, n] = [parseNumber(state.tolerance), parseNumber(state.iterations)];
    if (tol === null || n === null) return { ok: false, error: t("dlg.enterNumbers") };
    c.cracked = { tolerance: tol, max_iterations: n };
  }
  return { ok: true, spec: c };
}

function CaseForm({ loadCase, nonlinear, onSaved, typeSelect }: { loadCase?: LoadCase; nonlinear: boolean; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const first = model.load_patterns[0]?.id ?? "";
  const [id, setId] = useState(loadCase?.id ?? "");
  const [rows, setRows] = useState<CaseRow[]>(
    loadCase ? loadCase.loads.map((l) => ({ pattern: l.pattern, scale: inputNumber(l.scale) })) : first ? [{ pattern: first, scale: "1" }] : [],
  );
  const [error, setError] = useState("");
  const [cracked, setCracked] = useState(!!loadCase?.cracked);
  const [tolerance, setTolerance] = useState(inputNumber(loadCase?.cracked?.tolerance ?? CRACKED_DEFAULTS.tolerance));
  const [iterations, setIterations] = useState(String(loadCase?.cracked?.max_iterations ?? CRACKED_DEFAULTS.max_iterations));
  // A nonlinear static case: where it starts (zero or the end of an earlier nonlinear case) and its P-Delta; a
  // linear one: the stiffness it is solved on (the model's, a nonlinear case's end, or a cracked case's).
  const [start, setStart] = useState(loadCase?.nonlinear?.continue_from ?? "");
  const [geometry, setGeometry] = useState<string>(() => initialCaseGeometry(loadCase));
  const [nlCtrl, setNlCtrl] = useState(() => initialNonlinearControlState(model, loadCase));
  const [stiffnessFrom, setStiffnessFrom] = useState(loadCase?.stiffness === "unstressed" ? UNSTRESSED : (loadCase?.stiffness_from ?? ""));
  // A nonlinear case's displacement control and saved steps (a pushover).
  const [push, setPush] = usePushoverState(model, loadCase);
  const U = useUnits();
  const continuable = continuableCases(model, loadCase?.id ?? null);
  const stiffChoices = stiffnessCases(model, loadCase?.id ?? null);
  const setRow = (i: number, patch: Partial<CaseRow>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const save = () => {
    const built = buildLoadCaseSpec(
      model,
      nonlinear,
      { id, rows, cracked, tolerance, iterations, start, geometry, nlCtrl, stiffnessFrom, push },
      (text, q) => U.read(text, q),
      loadCase,
    );
    if (!built.ok) return setError(built.error);
    if (runInForm(() => runCommand("loadCase.set", { oldId: loadCase?.id ?? null, loadCase: built.spec }), setError)) onSaved(id.trim());
  };
  return (
    <div className="define-form combo-form">
      <h4>{loadCase ? t("df.loadCase", { id: loadCase.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <label className="row">
        <span>{t("dlg.name")}</span>
        <input aria-label={t("dlg.name")} value={id} onChange={(e) => setId(e.target.value)} style={{ width: 140 }} />
      </label>
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("lc.pattern")}</th>
            <th>{t("df.comboScale")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                <select aria-label={`${t("lc.pattern")} ${i + 1}`} value={r.pattern} onChange={(e) => setRow(i, { pattern: e.target.value })}>
                  {model.load_patterns.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.id}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <input aria-label={`${t("df.comboScale")} ${i + 1}`} value={r.scale} onChange={(e) => setRow(i, { scale: e.target.value })} style={{ width: 80 }} />
              </td>
              <td>
                <button aria-label={t("df.comboRemoveRow", { n: i + 1 })} onClick={() => setRows(rows.filter((_, k) => k !== i))}>
                  ✕
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="buttons">
        <button onClick={() => setRows([...rows, { pattern: first, scale: "1" }])} disabled={!first}>
          {t("df.comboAddRow")}
        </button>
      </div>
      <p className="hint">{t("df.casesHint")}</p>
      {nonlinear ? (
        <>
          <label className="row">
            <span>{t("lc.start")}</span>
            <select
              aria-label={t("lc.start")}
              value={start}
              disabled={geometry === "large"}
              title={geometry === "large" ? t("lc.largeNoStart") : undefined}
              onChange={(e) => setStart(e.target.value)}
            >
              <option value="">{t("lc.startZero")}</option>
              {[...new Set([...continuable, ...(start ? [start] : [])])].map((x) => (
                <option key={x} value={x}>
                  {t("lc.startEnd", { id: x })}
                </option>
              ))}
            </select>
          </label>
          {geometry === "large" && <p className="hint note">{t("lc.largeNoStart")}</p>}
          {start && <p className="hint note">{t("lc.resultsWithPrior")}</p>}
          <label className="row">
            <span>{t("lc.pDelta")}</span>
            <select
              aria-label={t("lc.pDelta")}
              value={geometry}
              onChange={(e) => {
                const g = e.target.value;
                setGeometry(g);
                if (g === "large") {
                  setStart("");
                  if (nlCtrl.events) setNlCtrl({ ...nlCtrl, events: "" });
                }
              }}
            >
              <option value="none">{t("lc.pDeltaNone")}</option>
              <option value="p-delta">{t("lc.pDeltaOwn")}</option>
              <option value="large">{t("lc.pDeltaLarge")}</option>
            </select>
          </label>
          {geometry === "large" && <p className="hint note">{t("lc.pDeltaLargeHint")}</p>}
          <p className="hint">{t("lc.nonlinearHint")}</p>
          <PushoverFields model={model} state={push} setState={setPush} />
          <NonlinearSolutionControls
            model={model}
            state={nlCtrl}
            setState={setNlCtrl}
            eventsDisabledReason={geometry === "large" ? t("lc.largeNoEvents") : undefined}
          />
        </>
      ) : (
        <>
          <label className="row">
            <span>{t("lc.stiffnessFrom")}</span>
            <select aria-label={t("lc.stiffnessFrom")} value={stiffnessFrom} disabled={cracked} onChange={(e) => setStiffnessFrom(e.target.value)}>
              <option value="">{t("lc.stiffnessModel")}</option>
              <option value={UNSTRESSED}>{t("lc.stiffnessUnstressed")}</option>
              {[...new Set([...stiffChoices, ...(stiffnessFrom && stiffnessFrom !== UNSTRESSED ? [stiffnessFrom] : [])])].map((x) => (
                <option key={x} value={x}>
                  {stiffnessOptionLabel(model, x)}
                </option>
              ))}
            </select>
          </label>
          {cracked && <p className="hint note">{t("lc.crackedNoStiffnessFrom")}</p>}
          {stiffnessFrom && stiffnessFrom !== UNSTRESSED && isStagedCase(model.load_cases.find((lc) => lc.id === stiffnessFrom)) && (
            <>
              <p className="hint note">{t("lc.stiffnessStagedHint", { id: stiffnessFrom })}</p>
              <p className="hint note">{t("lc.resultsOwnLoadsOnly")}</p>
            </>
          )}
          <p className="hint">{stiffChoices.length || stiffnessFrom ? t("lc.stiffnessHint") : `${t("lc.stiffnessHint")} ${t("lc.noNamable")}`}</p>
          <p className="hint">{t("lc.stiffnessCrackedHint")}</p>
          {stiffnessFrom === UNSTRESSED && <p className="hint">{t("lc.unstressedHint")}</p>}
          <label className="check">
            <input
              type="checkbox"
              checked={cracked}
              onChange={(e) => {
                setCracked(e.target.checked);
                if (e.target.checked) setStiffnessFrom("");
              }}
            />{" "}
            {t("lc.cracked")}
          </label>
          {cracked && (
            <div className="row">
              <NumberField label={t("lc.tolerance")} value={tolerance} onChange={setTolerance} width={80} />
              <NumberField label={t("lc.maxIterations")} value={iterations} onChange={setIterations} width={60} />
            </div>
          )}
          <p className="hint">{t("lc.crackedHint")}</p>
        </>
      )}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {loadCase ? t("dlg.apply") : t("dlg.add")}
        </button>
        {loadCase && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("loadCase.delete", { id: loadCase.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Display > Show Loads: the load pattern whose loads the model view draws, or none. */
export function ShowLoadsDialog() {
  const model = useStore((s) => s.model);
  const shown = useStore((s) => s.display.loadsPattern);
  const [pattern, setPattern] = useState(shown ?? model.load_patterns[0]?.id ?? "");
  const [types, setTypes] = useState<LoadTypes>(useStore.getState().display.loadTypes);
  const ok = () => {
    useStore.getState().setDisplay({ loadsPattern: pattern || null, loadTypes: types, mode: "model" });
    close();
  };
  return (
    <Dialog
      title={t("sl.title")}
      buttons={
        <>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <label className="row">
        <span>{t("sl.pattern")}</span>
        <select aria-label={t("sl.pattern")} value={pattern} onChange={(e) => setPattern(e.target.value)}>
          <option value="">{t("side.none")}</option>
          {model.load_patterns.map((p) => (
            <option key={p.id}>{p.id}</option>
          ))}
        </select>
      </label>
      <label className="row">
        <span>{t("sl.types")}</span>
        <select aria-label={t("sl.types")} value={types} onChange={(e) => setTypes(e.target.value as LoadTypes)}>
          {LOAD_TYPES.map((k) => (
            <option key={k} value={k}>
              {t(`sl.type.${k}` as Key)}
            </option>
          ))}
        </select>
      </label>
      <p className="hint">{t("sl.hint")}</p>
    </Dialog>
  );
}
