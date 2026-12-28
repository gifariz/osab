// Construction-stage load case form (Define > Load Cases > Construction stages).

import { useEffect, useState, type ReactNode } from "react";

import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { BackendError, backend } from "../../ipc/backend";
import { ALL } from "../../model/groups";
import { namableCases, withStories, type LoadCaseSpec } from "../../model/ops";
import { cleanStage, parseStageMessage, resolveStageGroup, singleStagedCaseModel, stageDisplayName } from "../../model/stages";
import type { Id, LoadCase, Model, Stage, StageAdd, StageChange, StageLoad, StageLoadOn, StageRemove } from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { NumberField, parseNumber } from "../Dialog";
import {
  NonlinearSolutionControls,
  initialNonlinearControlState,
  parseNonlinearControlState,
  type NonlinearControlState,
} from "./NonlinearSolutionControls";
import { runInForm } from "./runInForm";

interface RemoveRow {
  group: string;
  extra?: Record<string, unknown>;
}

interface ChangeRow {
  group: string;
  section: string;
  loads: "keep" | "drop";
  extra?: Record<string, unknown>;
}

interface AddRow {
  group: string;
  age: string;
  extra?: Record<string, unknown>;
}

interface LoadRow {
  pattern: string;
  scale: string;
  /** "" (not chosen), "all", "added", or "group:<id>". */
  on: string;
  extra?: Record<string, unknown>;
}

interface StageRow {
  name: string;
  days: string;
  remove: RemoveRow[];
  change: ChangeRow[];
  add: AddRow[];
  loads: LoadRow[];
  extra?: Record<string, unknown>;
}

const GROUP_PREFIX = "group:";

function encodeOn(on: StageLoadOn | undefined): string {
  if (on === "all" || on === "added") return on;
  if (on && typeof on === "object" && "group" in on) return `${GROUP_PREFIX}${on.group}`;
  return "";
}

function decodeOn(v: string): StageLoadOn | null {
  if (v === "all" || v === "added") return v;
  if (v.startsWith(GROUP_PREFIX)) {
    const g = v.slice(GROUP_PREFIX.length);
    return g ? { group: g } : null;
  }
  return null;
}

function extraFields(obj: object, known: readonly string[]): Record<string, unknown> | undefined {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(obj)) {
    if (!known.includes(k)) out[k] = structuredClone(v);
  }
  return Object.keys(out).length ? out : undefined;
}

function stageToRow(s: Stage): StageRow {
  return {
    name: s.name ?? "",
    days: s.days !== undefined && s.days !== 0 ? inputNumber(s.days) : "",
    remove: (s.remove ?? []).map((r) => ({ group: r.group, extra: extraFields(r, ["group"]) })),
    change: (s.change ?? []).map((ch) => ({
      group: ch.group,
      section: ch.section,
      loads: ch.loads === "drop" ? "drop" : "keep",
      extra: extraFields(ch, ["group", "section", "loads"]),
    })),
    add: (s.add ?? []).map((a) => ({
      group: a.group,
      age: a.age !== undefined && a.age !== 0 ? inputNumber(a.age) : "",
      extra: extraFields(a, ["group", "age"]),
    })),
    loads: (s.loads ?? []).map((l) => ({
      pattern: l.pattern,
      scale: l.scale !== undefined ? inputNumber(l.scale) : "1",
      on: encodeOn(l.on),
      extra: extraFields(l, ["pattern", "scale", "on"]),
    })),
    extra: extraFields(s, ["name", "days", "remove", "change", "add", "loads"]),
  };
}

function emptyStage(): StageRow {
  return { name: "", days: "", remove: [], change: [], add: [], loads: [] };
}

function groupHasFrames(m: Model, groupId: Id): boolean {
  const g = resolveStageGroup(m, groupId);
  return (g?.frames.length ?? 0) > 0;
}

/** Sections offered for a Change section row: frame sections for a frame group, area sections for an area group. */
function sectionsForGroup(m: Model, groupId: Id, currentSection: string): Id[] {
  const g = resolveStageGroup(m, groupId);
  const hasFrames = (g?.frames.length ?? 0) > 0;
  const hasAreas = (g?.areas.length ?? 0) > 0;
  let list: Id[];
  if (hasFrames && !hasAreas) list = m.sections.map((s) => s.id);
  else if (hasAreas && !hasFrames) list = m.area_sections.map((s) => s.id);
  else list = [...m.sections.map((s) => s.id), ...m.area_sections.map((s) => s.id)];
  const unique = [...new Set(list)];
  if (currentSection && !unique.includes(currentSection)) unique.push(currentSection);
  return unique;
}

export interface StageCaseFormInput {
  id: string;
  stages: StageRow[];
  saveEvery: boolean;
  stageSteps: string;
  start: string;
  geometry: string;
  nlCtrl: NonlinearControlState;
  timeEffects: boolean;
  timeSteps: string;
  timeGrid: "growing" | "equal";
  frameCreep: "consistent" | "end_forces";
}

/** Initial form state for an existing or new staged case (shared with tests for lossless Apply checks). */
export function initialStageFormState(model: Model, loadCase?: LoadCase): StageCaseFormInput {
  return {
    id: loadCase?.id ?? "",
    stages: loadCase?.nonlinear?.stages?.length ? loadCase.nonlinear.stages.map(stageToRow) : [emptyStage()],
    saveEvery: loadCase?.nonlinear?.save_stages === "each",
    stageSteps: loadCase?.nonlinear?.stage_steps !== undefined ? String(loadCase.nonlinear.stage_steps) : "1",
    start: loadCase?.nonlinear?.continue_from ?? "",
    geometry: loadCase?.nonlinear?.geometry === "p-delta" ? "p-delta" : "none",
    nlCtrl: initialNonlinearControlState(model, loadCase),
    timeEffects: loadCase?.nonlinear?.time_effects === true,
    timeSteps: loadCase?.nonlinear?.time_steps !== undefined ? String(loadCase.nonlinear.time_steps) : "",
    timeGrid: loadCase?.nonlinear?.time_grid === "equal" ? "equal" : "growing",
    frameCreep: loadCase?.nonlinear?.frame_creep === "end_forces" ? "end_forces" : "consistent",
  };
}

/** Pure builder behind Apply on the construction-stage form (exported for round-trip tests). */
export function buildStageCaseSpec(
  input: StageCaseFormInput,
  loadCase?: LoadCase,
): { spec: LoadCaseSpec } | { formError: string; rows: Record<string, string> } {
  const { id, stages, saveEvery, stageSteps, start, geometry, nlCtrl, timeEffects, timeSteps, timeGrid, frameCreep } = input;
  const rows: Record<string, string> = {};
  const builtStages: Stage[] = [];
  const seenNames = new Set<string>();

  if (!stages.length) {
    return { formError: t("stg.errNoStages"), rows };
  }

  for (let si = 0; si < stages.length; si++) {
    const s = stages[si];
    const dispName = stageDisplayName({ name: s.name }, si);
    if (seenNames.has(dispName)) {
      rows[`stage:${si}:name`] = t("stg.errDuplicateName", { name: dispName });
    }
    seenNames.add(dispName);

    let daysNum: number | undefined;
    if (s.days.trim() !== "") {
      const d = parseNumber(s.days);
      if (d === null || d < 0) rows[`stage:${si}:days`] = t("stg.errDays");
      else if (d !== 0) daysNum = d;
    }

    const remove: StageRemove[] = [];
    s.remove.forEach((r, ri) => {
      if (!r.group) rows[`stage:${si}:remove:${ri}`] = t("stg.errPickGroup");
      else remove.push({ ...(r.extra ?? {}), group: r.group });
    });

    const change: StageChange[] = [];
    s.change.forEach((ch, ci) => {
      if (!ch.group) rows[`stage:${si}:change:${ci}`] = t("stg.errPickGroup");
      else if (!ch.section) rows[`stage:${si}:change:${ci}`] = t("stg.errPickSection");
      else {
        const item: StageChange = { ...(ch.extra ?? {}), group: ch.group, section: ch.section };
        if (ch.loads === "drop") item.loads = "drop";
        change.push(item);
      }
    });

    const add: StageAdd[] = [];
    s.add.forEach((a, ai) => {
      if (!a.group) rows[`stage:${si}:add:${ai}`] = t("stg.errPickGroup");
      else {
        const item: StageAdd = { ...(a.extra ?? {}), group: a.group };
        if (a.age.trim() !== "") {
          const v = parseNumber(a.age);
          if (v === null || v < 0) rows[`stage:${si}:add:${ai}`] = t("stg.errAge");
          else if (v !== 0) item.age = v;
        }
        add.push(item);
      }
    });

    const loads: StageLoad[] = [];
    s.loads.forEach((l, li) => {
      const sc = l.scale.trim() === "" ? 1 : parseNumber(l.scale);
      const on = decodeOn(l.on);
      if (!l.pattern) rows[`stage:${si}:load:${li}`] = t("stg.errPickPattern");
      else if (sc === null) rows[`stage:${si}:load:${li}`] = t("err.caseScale");
      else if (!on) rows[`stage:${si}:load:${li}`] = t("stg.errPickOn");
      else {
        const item: StageLoad = { ...(l.extra ?? {}), pattern: l.pattern, on };
        if (sc !== 1) item.scale = sc;
        loads.push(item);
      }
    });

    const stageObj: Stage = { ...(s.extra ?? {}) };
    if (s.name.trim()) stageObj.name = s.name.trim();
    if (daysNum !== undefined) stageObj.days = daysNum;
    if (remove.length) stageObj.remove = remove;
    if (change.length) stageObj.change = change;
    if (add.length) stageObj.add = add;
    if (loads.length) stageObj.loads = loads;
    builtStages.push(stageObj);
  }

  let stepsNum: number | undefined;
  const n = stageSteps.trim() === "" ? 1 : parseNumber(stageSteps);
  if (n === null || !Number.isInteger(n) || n < 1) {
    return { formError: t("stg.errStageSteps"), rows };
  }
  if (n > 1) stepsNum = n;

  let timeStepsNum: number | undefined;
  if (timeEffects) {
    const ts = timeSteps.trim() === "" ? null : parseNumber(timeSteps);
    if (ts === null || !Number.isInteger(ts) || (ts !== 1 && ts < 3)) {
      return { formError: t("stg.errTimeSteps"), rows };
    }
    timeStepsNum = ts;
  }

  const parsedCtrl = parseNonlinearControlState(nlCtrl);
  if (!parsedCtrl.ok) {
    return { formError: parsedCtrl.error, rows };
  }

  if (Object.keys(rows).length > 0) {
    return { formError: t("stg.errFixRows"), rows };
  }

  // Preserve unknown/future fields (and max_steps) from an existing nonlinear object, never writing forbidden static/pushover fields.
  const nl: NonNullable<LoadCase["nonlinear"]> = { ...(loadCase?.nonlinear ? structuredClone(loadCase.nonlinear) : {}) };
  delete nl.control;
  delete nl.save;
  if (parsedCtrl.events) nl.events = parsedCtrl.events;
  else delete nl.events;
  if (parsedCtrl.tolerance !== undefined) nl.tolerance = parsedCtrl.tolerance;
  else delete nl.tolerance;
  if (parsedCtrl.iterations) nl.iterations = parsedCtrl.iterations;
  else delete nl.iterations;
  nl.stages = builtStages;
  if (saveEvery) nl.save_stages = "each";
  else delete nl.save_stages;
  if (stepsNum !== undefined) nl.stage_steps = stepsNum;
  else delete nl.stage_steps;

  if (start) nl.continue_from = start;
  else delete nl.continue_from;
  if (geometry === "p-delta") nl.geometry = "p-delta";
  else delete nl.geometry;
  if (timeEffects) {
    nl.time_effects = true;
    nl.time_steps = timeStepsNum;
    if (timeGrid === "equal") nl.time_grid = "equal";
    else delete nl.time_grid;
    if (frameCreep === "end_forces") nl.frame_creep = "end_forces";
    else delete nl.frame_creep;
  } else {
    delete nl.time_effects;
    delete nl.time_steps;
    delete nl.time_grid;
    delete nl.frame_creep;
  }

  return {
    spec: {
      id,
      loads: [],
      nonlinear: nl,
      stiffness_from: null,
      stiffness: null,
    },
  };
}

interface StageCheckState {
  top: string[];
  byStage: Record<number, string[]>;
  ok: boolean;
}

/** Keeps an in-flight solver check across remounts when a newly added or renamed case changes formKey. */
const pendingCheckByCase = new Map<string, Promise<StageCheckState>>();

async function runStageMeshCheck(spec: LoadCaseSpec, showOk: boolean): Promise<StageCheckState> {
  const trimmedId = spec.id.trim() || "STAGES";
  const nl = spec.nonlinear ? { ...spec.nonlinear, stages: (spec.nonlinear.stages ?? []).map(cleanStage) } : undefined;
  const single = singleStagedCaseModel(withStories(useStore.getState().model), {
    id: trimmedId,
    loads: [],
    ...(nl ? { nonlinear: nl } : {}),
  });
  try {
    await backend.mesh(single);
    return { top: [], byStage: {}, ok: showOk };
  } catch (e) {
    const msg = e instanceof BackendError ? e.report.message : e instanceof Error ? e.message : String(e);
    const parsed = parseStageMessage(msg, trimmedId, nl?.stages ?? []);
    return parsed.stageIndex !== null
      ? { top: [], byStage: { [parsed.stageIndex]: [parsed.text] }, ok: false }
      : { top: [parsed.text], byStage: {}, ok: false };
  }
}

export function StageCaseForm({
  loadCase,
  onSaved,
  typeSelect,
}: {
  loadCase?: LoadCase;
  onSaved(id: string | null): void;
  typeSelect?: ReactNode;
}) {
  const model = useStore((s) => s.model);
  const groups = (model.groups ?? []).map((g) => g.id);
  const patterns = model.load_patterns.map((p) => p.id);

  const [id, setId] = useState(loadCase?.id ?? "");
  const [stages, setStages] = useState<StageRow[]>(() =>
    loadCase?.nonlinear?.stages?.length ? loadCase.nonlinear.stages.map(stageToRow) : [emptyStage()],
  );
  const [saveEvery, setSaveEvery] = useState(() => loadCase?.nonlinear?.save_stages === "each");
  const [stageSteps, setStageSteps] = useState(() =>
    loadCase?.nonlinear?.stage_steps !== undefined ? String(loadCase.nonlinear.stage_steps) : "1",
  );
  const [start, setStart] = useState(loadCase?.nonlinear?.continue_from ?? "");
  const [geometry, setGeometry] = useState(loadCase?.nonlinear?.geometry === "p-delta" ? "p-delta" : "none");
  const [nlCtrl, setNlCtrl] = useState(() => initialNonlinearControlState(model, loadCase));
  const [timeEffects, setTimeEffects] = useState(() => loadCase?.nonlinear?.time_effects === true);
  const [timeSteps, setTimeSteps] = useState(() =>
    loadCase?.nonlinear?.time_steps !== undefined ? String(loadCase.nonlinear.time_steps) : "",
  );
  const [timeGrid, setTimeGrid] = useState<"growing" | "equal">(() =>
    loadCase?.nonlinear?.time_grid === "equal" ? "equal" : "growing",
  );
  const [frameCreep, setFrameCreep] = useState<"consistent" | "end_forces">(() =>
    loadCase?.nonlinear?.frame_creep === "end_forces" ? "end_forces" : "consistent",
  );
  const [error, setError] = useState("");
  const [rowErrors, setRowErrors] = useState<Record<string, string>>({});
  const [checking, setChecking] = useState(() => !!(loadCase?.id && pendingCheckByCase.has(loadCase.id)));
  const [solverCheck, setSolverCheck] = useState<StageCheckState>({ top: [], byStage: {}, ok: false });

  useEffect(() => {
    if (!loadCase?.id) return;
    const pending = pendingCheckByCase.get(loadCase.id);
    if (!pending) return;
    let cancelled = false;
    setChecking(true);
    pending.then((res) => {
      if (cancelled) return;
      pendingCheckByCase.delete(loadCase.id);
      setSolverCheck(res);
      setChecking(false);
    });
    return () => {
      cancelled = true;
    };
  }, [loadCase?.id]);

  const namable = namableCases(model, loadCase?.id ?? null);

  const updateStage = (si: number, fn: (s: StageRow) => StageRow) => {
    setStages((prev) => prev.map((s, i) => (i === si ? fn(s) : s)));
  };

  /** The messages stand at stage numbers: a stage copied, deleted or moved takes them off until the next check. */
  const clearMessages = () => {
    setError("");
    setRowErrors({});
    setSolverCheck({ top: [], byStage: {}, ok: false });
  };
  const addStage = () => setStages((prev) => [...prev, emptyStage()]);
  const copyStage = (si: number) => {
    clearMessages();
    setStages((prev) => {
      const copy = structuredClone(prev[si]);
      if (copy.name) copy.name = `${copy.name}-copy`;
      const next = [...prev];
      next.splice(si + 1, 0, copy);
      return next;
    });
  };
  const deleteStage = (si: number) => {
    clearMessages();
    setStages((prev) => prev.filter((_, i) => i !== si));
  };
  const moveStage = (si: number, delta: -1 | 1) => {
    clearMessages();
    setStages((prev) => {
      const target = si + delta;
      if (target < 0 || target >= prev.length) return prev;
      const next = [...prev];
      [next[si], next[target]] = [next[target], next[si]];
      return next;
    });
  };

  const buildSpec = () =>
    buildStageCaseSpec(
      { id, stages, saveEvery, stageSteps, start, geometry, nlCtrl, timeEffects, timeSteps, timeGrid, frameCreep },
      loadCase,
    );

  const runMeshCheck = async (spec: LoadCaseSpec, showOk: boolean): Promise<StageCheckState> => {
    setChecking(true);
    try {
      const res = await runStageMeshCheck(spec, showOk);
      setSolverCheck(res);
      return res;
    } finally {
      setChecking(false);
    }
  };

  const checkOnly = async () => {
    clearMessages();
    const built = buildSpec();
    if ("formError" in built) {
      setRowErrors(built.rows);
      setError(built.formError);
      return;
    }
    await runMeshCheck(built.spec, true);
  };

  const save = async () => {
    clearMessages();
    const built = buildSpec();
    if ("formError" in built) {
      setRowErrors(built.rows);
      setError(built.formError);
      return;
    }
    if (!runInForm(() => runCommand("loadCase.set", { oldId: loadCase?.id ?? null, loadCase: built.spec }), setError)) {
      return;
    }
    const savedId = id.trim();
    if (loadCase?.id !== savedId) {
      pendingCheckByCase.set(savedId, runStageMeshCheck(built.spec, false));
      onSaved(savedId);
      return;
    }
    await runMeshCheck(built.spec, false);
    onSaved(savedId);
  };

  const groupOptions = (current: string) => {
    const list = [ALL, ...groups.filter((g) => g !== ALL)];
    if (current && !list.includes(current)) list.push(current);
    return list;
  };
  const groupLabel = (g: string) => (g === ALL ? t("stg.allGroup") : g);

  const patternOptions = (current: string) => {
    const list = [...patterns];
    if (current && !list.includes(current)) list.push(current);
    return list;
  };

  return (
    <div className="define-form combo-form stage-case-form">
      <h4>{loadCase ? t("df.loadCase", { id: loadCase.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <label className="row">
        <span>{t("dlg.name")}</span>
        <input aria-label={t("dlg.name")} value={id} onChange={(e) => setId(e.target.value)} style={{ width: 160 }} />
      </label>

      <label className="row">
        <span>{t("lc.start")}</span>
        <select aria-label={t("lc.start")} value={start} onChange={(e) => setStart(e.target.value)}>
          <option value="">{t("lc.startZero")}</option>
          {[...new Set([...namable, ...(start ? [start] : [])])].map((x) => (
            <option key={x} value={x}>
              {t("lc.startEnd", { id: x })}
            </option>
          ))}
        </select>
      </label>
      <p className="hint">{t("stg.continueFromHint")}</p>
      {start && <p className="hint note">{t("lc.resultsWithPrior")}</p>}

      <label className="row">
        <span>{t("lc.pDelta")}</span>
        <select aria-label={t("lc.pDelta")} value={geometry} onChange={(e) => setGeometry(e.target.value)}>
          <option value="none">{t("lc.pDeltaNone")}</option>
          <option value="p-delta">{t("lc.pDeltaOwn")}</option>
        </select>
      </label>
      <p className="hint">{t("stg.pDeltaHint")}</p>

      {groups.length === 0 && <p className="hint note">{t("stg.noGroups")}</p>}

      {error && <p className="error">{error}</p>}
      {solverCheck.top.map((msg, i) => (
        <p key={`top-${i}`} className="error stage-top-err" role="alert">
          {msg}
        </p>
      ))}
      {solverCheck.ok && <p className="hint note stage-check-ok">{t("stg.checkOk")}</p>}

      <div className="stage-list" role="region" aria-label={t("stg.stagesTable")}>
        {stages.map((s, si) => {
          const nameErr = rowErrors[`stage:${si}:name`];
          const daysErr = rowErrors[`stage:${si}:days`];
          const solverErrs = solverCheck.byStage[si] ?? [];
          const hasStageErr = Boolean(nameErr || daysErr || solverErrs.length);
          return (
            <div
              key={si}
              className={`stage-block${hasStageErr ? " stage-has-error" : ""}`}
              data-stage-index={si}
              data-stage-error={hasStageErr ? "true" : undefined}
            >
              <div className="stage-head">
                <span className="stage-num">{si + 1}</span>
                <input
                  aria-label={t("stg.stageNameAria", { n: si + 1 })}
                  placeholder={`Stage ${si + 1}`}
                  value={s.name}
                  onChange={(e) => updateStage(si, (st) => ({ ...st, name: e.target.value }))}
                  style={{ width: 140 }}
                />
                <label className="stage-days" title={t("stg.daysHint")}>
                  <span>{t("stg.days")}</span>
                  <input
                    aria-label={t("stg.stageDaysAria", { n: si + 1 })}
                    placeholder="0"
                    value={s.days}
                    onChange={(e) => updateStage(si, (st) => ({ ...st, days: e.target.value }))}
                    style={{ width: 64 }}
                  />
                </label>
                <div className="stage-head-btns">
                  <button type="button" aria-label={t("stg.copyStageAria", { n: si + 1 })} onClick={() => copyStage(si)}>
                    {t("stg.copy")}
                  </button>
                  <button
                    type="button"
                    aria-label={t("stg.moveUpAria", { n: si + 1 })}
                    disabled={si === 0}
                    onClick={() => moveStage(si, -1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={t("stg.moveDownAria", { n: si + 1 })}
                    disabled={si === stages.length - 1}
                    onClick={() => moveStage(si, 1)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    aria-label={t("stg.deleteStageAria", { n: si + 1 })}
                    disabled={stages.length <= 1}
                    onClick={() => deleteStage(si)}
                  >
                    ✕
                  </button>
                </div>
              </div>
              <p className="hint note stage-days-hint">{t("stg.daysHint")}</p>
              {nameErr && <p className="error stage-inline-err">{nameErr}</p>}
              {daysErr && <p className="error stage-inline-err">{daysErr}</p>}
              {solverErrs.map((msg, ei) => (
                <p key={`se-${ei}`} className="error stage-inline-err" role="alert">
                  {msg}
                </p>
              ))}

              <div className="stage-ops">
                {/* 1. Remove */}
                {s.remove.map((r, ri) => (
                  <div key={`rem-${ri}`} className="stage-op-row">
                    <span className="stage-op-kind">{t("stg.op.remove")}</span>
                    <select
                      aria-label={t("stg.opGroupAria", { stage: si + 1, op: t("stg.op.remove"), n: ri + 1 })}
                      value={r.group}
                      onChange={(e) =>
                        updateStage(si, (st) => ({
                          ...st,
                          remove: st.remove.map((x, k) => (k === ri ? { ...x, group: e.target.value } : x)),
                        }))
                      }
                    >
                      <option value="">{t("stg.pickGroup")}</option>
                      {groupOptions(r.group).map((g) => (
                        <option key={g} value={g}>
                          {groupLabel(g)}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      aria-label={t("stg.opDeleteAria", { stage: si + 1, op: t("stg.op.remove"), n: ri + 1 })}
                      onClick={() => updateStage(si, (st) => ({ ...st, remove: st.remove.filter((_, k) => k !== ri) }))}
                    >
                      ✕
                    </button>
                    {rowErrors[`stage:${si}:remove:${ri}`] && (
                      <span className="error stage-row-err">{rowErrors[`stage:${si}:remove:${ri}`]}</span>
                    )}
                  </div>
                ))}

                {/* 2. Change section */}
                {s.change.map((ch, ci) => {
                  const secs = sectionsForGroup(model, ch.group, ch.section);
                  return (
                    <div key={`chg-${ci}`} className="stage-op-wrap">
                      <div className="stage-op-row">
                        <span className="stage-op-kind">{t("stg.op.change")}</span>
                        <select
                          aria-label={t("stg.opGroupAria", { stage: si + 1, op: t("stg.op.change"), n: ci + 1 })}
                          value={ch.group}
                          onChange={(e) => {
                            const nextGroup = e.target.value;
                            const nextSecs = sectionsForGroup(model, nextGroup, "");
                            updateStage(si, (st) => ({
                              ...st,
                              change: st.change.map((x, k) =>
                                k === ci
                                  ? { ...x, group: nextGroup, section: nextSecs.includes(x.section) ? x.section : (nextSecs[0] ?? "") }
                                  : x,
                              ),
                            }));
                          }}
                        >
                          <option value="">{t("stg.pickGroup")}</option>
                          {groupOptions(ch.group).map((g) => (
                            <option key={g} value={g}>
                              {groupLabel(g)}
                            </option>
                          ))}
                        </select>
                        <select
                          aria-label={t("stg.opSectionAria", { stage: si + 1, n: ci + 1 })}
                          value={ch.section}
                          onChange={(e) =>
                            updateStage(si, (st) => ({
                              ...st,
                              change: st.change.map((x, k) => (k === ci ? { ...x, section: e.target.value } : x)),
                            }))
                          }
                        >
                          <option value="">{t("stg.pickSection")}</option>
                          {secs.map((sec) => (
                            <option key={sec} value={sec}>
                              {sec}
                            </option>
                          ))}
                        </select>
                        <select
                          aria-label={t("stg.opLoadsAria", { stage: si + 1, n: ci + 1 })}
                          value={ch.loads}
                          onChange={(e) =>
                            updateStage(si, (st) => ({
                              ...st,
                              change: st.change.map((x, k) => (k === ci ? { ...x, loads: e.target.value as "keep" | "drop" } : x)),
                            }))
                          }
                        >
                          <option value="keep">{t("stg.loadsKeep")}</option>
                          <option value="drop">{t("stg.loadsDrop")}</option>
                        </select>
                        <button
                          type="button"
                          aria-label={t("stg.opDeleteAria", { stage: si + 1, op: t("stg.op.change"), n: ci + 1 })}
                          onClick={() => updateStage(si, (st) => ({ ...st, change: st.change.filter((_, k) => k !== ci) }))}
                        >
                          ✕
                        </button>
                        {rowErrors[`stage:${si}:change:${ci}`] && (
                          <span className="error stage-row-err">{rowErrors[`stage:${si}:change:${ci}`]}</span>
                        )}
                      </div>
                      {ch.loads === "drop" && <p className="hint note stage-drop-hint">{t("stg.dropHint")}</p>}
                      {groupHasFrames(model, ch.group) && (
                        <p className="hint note stage-frame-material-hint">{t("stg.frameMaterialHint")}</p>
                      )}
                    </div>
                  );
                })}

                {/* 3. Add */}
                {s.add.map((a, ai) => (
                  <div key={`add-${ai}`} className="stage-op-row">
                    <span className="stage-op-kind">{t("stg.op.add")}</span>
                    <select
                      aria-label={t("stg.opGroupAria", { stage: si + 1, op: t("stg.op.add"), n: ai + 1 })}
                      value={a.group}
                      onChange={(e) =>
                        updateStage(si, (st) => ({
                          ...st,
                          add: st.add.map((x, k) => (k === ai ? { ...x, group: e.target.value } : x)),
                        }))
                      }
                    >
                      <option value="">{t("stg.pickGroup")}</option>
                      {groupOptions(a.group).map((g) => (
                        <option key={g} value={g}>
                          {groupLabel(g)}
                        </option>
                      ))}
                    </select>
                    {(timeEffects || a.age.trim() !== "") && (
                      <label className="stage-age">
                        <span>{t("stg.ageWhenAdded")}</span>
                        <input
                          aria-label={t("stg.opAgeAria", { stage: si + 1, n: ai + 1 })}
                          placeholder="0"
                          value={a.age}
                          onChange={(e) =>
                            updateStage(si, (st) => ({
                              ...st,
                              add: st.add.map((x, k) => (k === ai ? { ...x, age: e.target.value } : x)),
                            }))
                          }
                          style={{ width: 64 }}
                        />
                      </label>
                    )}
                    <button
                      type="button"
                      aria-label={t("stg.opDeleteAria", { stage: si + 1, op: t("stg.op.add"), n: ai + 1 })}
                      onClick={() => updateStage(si, (st) => ({ ...st, add: st.add.filter((_, k) => k !== ai) }))}
                    >
                      ✕
                    </button>
                    {rowErrors[`stage:${si}:add:${ai}`] && (
                      <span className="error stage-row-err">{rowErrors[`stage:${si}:add:${ai}`]}</span>
                    )}
                  </div>
                ))}

                {/* 4. Load */}
                {s.loads.map((l, li) => (
                  <div key={`load-${li}`} className="stage-op-row">
                    <span className="stage-op-kind">{t("stg.op.load")}</span>
                    <select
                      aria-label={t("stg.opPatternAria", { stage: si + 1, n: li + 1 })}
                      value={l.pattern}
                      onChange={(e) =>
                        updateStage(si, (st) => ({
                          ...st,
                          loads: st.loads.map((x, k) => (k === li ? { ...x, pattern: e.target.value } : x)),
                        }))
                      }
                    >
                      <option value="">{t("stg.pickPattern")}</option>
                      {patternOptions(l.pattern).map((p) => (
                        <option key={p} value={p}>
                          {p}
                        </option>
                      ))}
                    </select>
                    <input
                      aria-label={t("stg.opScaleAria", { stage: si + 1, n: li + 1 })}
                      value={l.scale}
                      onChange={(e) =>
                        updateStage(si, (st) => ({
                          ...st,
                          loads: st.loads.map((x, k) => (k === li ? { ...x, scale: e.target.value } : x)),
                        }))
                      }
                      style={{ width: 56 }}
                    />
                    <select
                      aria-label={t("stg.opOnAria", { stage: si + 1, n: li + 1 })}
                      value={l.on}
                      onChange={(e) =>
                        updateStage(si, (st) => ({
                          ...st,
                          loads: st.loads.map((x, k) => (k === li ? { ...x, on: e.target.value } : x)),
                        }))
                      }
                    >
                      <option value="">{t("stg.pickOn")}</option>
                      <option value="all">{t("stg.onAll")}</option>
                      <option value="added">{t("stg.onAdded")}</option>
                      {groupOptions(l.on.startsWith(GROUP_PREFIX) ? l.on.slice(GROUP_PREFIX.length) : "").map((g) => (
                        <option key={g} value={`${GROUP_PREFIX}${g}`}>
                          {groupLabel(g)}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      aria-label={t("stg.opDeleteAria", { stage: si + 1, op: t("stg.op.load"), n: li + 1 })}
                      onClick={() => updateStage(si, (st) => ({ ...st, loads: st.loads.filter((_, k) => k !== li) }))}
                    >
                      ✕
                    </button>
                    {rowErrors[`stage:${si}:load:${li}`] && (
                      <span className="error stage-row-err">{rowErrors[`stage:${si}:load:${li}`]}</span>
                    )}
                  </div>
                ))}
              </div>

              <div className="stage-add-ops">
                <button
                  type="button"
                  aria-label={t("stg.addOpAria", { stage: si + 1, op: t("stg.op.remove") })}
                  onClick={() => updateStage(si, (st) => ({ ...st, remove: [...st.remove, { group: ALL }] }))}
                >
                  + {t("stg.op.remove")}
                </button>
                <button
                  type="button"
                  aria-label={t("stg.addOpAria", { stage: si + 1, op: t("stg.op.change") })}
                  onClick={() => {
                    const g = ALL;
                    const secs = sectionsForGroup(model, g, "");
                    updateStage(si, (st) => ({
                      ...st,
                      change: [...st.change, { group: g, section: secs[0] ?? "", loads: "keep" }],
                    }));
                  }}
                >
                  + {t("stg.op.change")}
                </button>
                <button
                  type="button"
                  aria-label={t("stg.addOpAria", { stage: si + 1, op: t("stg.op.add") })}
                  onClick={() => updateStage(si, (st) => ({ ...st, add: [...st.add, { group: ALL, age: "" }] }))}
                >
                  + {t("stg.op.add")}
                </button>
                <button
                  type="button"
                  aria-label={t("stg.addOpAria", { stage: si + 1, op: t("stg.op.load") })}
                  onClick={() =>
                    updateStage(si, (st) => ({
                      ...st,
                      loads: [...st.loads, { pattern: patterns[0] ?? "", scale: "1", on: "all" }],
                    }))
                  }
                >
                  + {t("stg.op.load")}
                </button>
              </div>
            </div>
          );
        })}
      </div>

      <div className="buttons">
        <button type="button" onClick={addStage}>
          {t("stg.addStage")}
        </button>
      </div>

      <p className="hint">{t("stg.orderHint")}</p>

      <label className="check">
        <input type="checkbox" checked={saveEvery} onChange={(e) => setSaveEvery(e.target.checked)} /> {t("stg.saveEvery")}
      </label>
      <NumberField label={t("stg.loadSteps")} value={stageSteps} onChange={setStageSteps} width={70} />
      <p className="hint">{t("stg.loadStepsHint")}</p>

      <fieldset>
        <legend>{t("stg.timeEffectsGroup")}</legend>
        <label className="check">
          <input type="checkbox" checked={timeEffects} onChange={(e) => setTimeEffects(e.target.checked)} />{" "}
          {t("stg.timeEffects")}
        </label>
        {timeEffects && (
          <>
            <NumberField label={t("stg.timeSteps")} value={timeSteps} onChange={setTimeSteps} width={70} />
            <label className="row">
              <span>{t("stg.timeGrid")}</span>
              <select value={timeGrid} onChange={(e) => setTimeGrid(e.target.value as "growing" | "equal")}>
                <option value="growing">{t("stg.timeGrid.growing")}</option>
                <option value="equal">{t("stg.timeGrid.equal")}</option>
              </select>
            </label>
            <p className="hint">{t("stg.timeGridHint")}</p>
            <label className="row">
              <span>{t("stg.frameCreep")}</span>
              <select value={frameCreep} onChange={(e) => setFrameCreep(e.target.value as "consistent" | "end_forces")}>
                <option value="consistent">{t("stg.frameCreep.consistent")}</option>
                <option value="end_forces">{t("stg.frameCreep.end_forces")}</option>
              </select>
            </label>
            <p className="hint">{t("stg.frameCreepHint")}</p>
          </>
        )}
      </fieldset>

      <NonlinearSolutionControls model={model} state={nlCtrl} setState={setNlCtrl} extraHint={t("stg.solutionControlHint")} />

      <div className="buttons">
        <button className="primary" disabled={checking} onClick={() => void save()}>
          {loadCase ? t("dlg.apply") : t("dlg.add")}
        </button>
        <button type="button" disabled={checking} onClick={() => void checkOnly()}>
          {t("stg.checkStages")}
        </button>
        {loadCase && (
          <button
            disabled={checking}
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
