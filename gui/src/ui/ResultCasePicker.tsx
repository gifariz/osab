// The result shown: which kinds of results are listed (load cases, combinations), then the case or
// combination, then Max / Min / Step where it has more than one value, then the step number.

import { useRef, useState } from "react";

import { t } from "../i18n";
import { caseStatus } from "../model/caseStatus";
import { chainHasStaged, isStagedCase, stageResultContext } from "../model/stages";
import { stageLastShownText, stageOptionLabel, stageStoppedInfo } from "../scene/stageLabels";
import type { CaseResult, Results } from "../model/types";
import { caseOf, resultKey } from "../scene/buildResultsScene";
import { useStore } from "../state/store";
import { statusText } from "./caseStatus";
import { backend } from "../ipc/backend";
import { isSnapshot, stepCoordinate, useStepTable } from "./stepTables";
import { playable } from "../model/historyPlayback";

/** The values a case or combination has: Max and Min of an envelope, steps 1..n of a multi-step case. */
export function stepsOf(r: Results, id: string): { envelope: boolean; steps: number[] } {
  const all = r.cases.filter((c) => c.id === id);
  return {
    envelope: all.some((c) => c.step === "max" || c.step === "min"),
    steps: all.map((c) => c.step).filter((s): s is number => typeof s === "number"),
  };
}

const isCombination = (c: CaseResult) => c.combination !== undefined;

export function ResultCasePicker({ results }: { results: Results }) {
  const caseId = useStore((s) => s.display.caseId);
  const hideAbsentStages = useStore((s) => s.display.hideAbsentStages);
  const model = useStore((s) => s.model);
  const setDisplay = useStore((s) => s.setDisplay);
  const current = caseOf(results, caseId);
  const [kinds, setKinds] = useState({ cases: true, combos: true });
  const hasCombos = results.cases.some(isCombination);
  const hasCases = results.cases.some((c) => !isCombination(c));
  // Each case or combination once, in the run's order, of the kinds ticked (the current one always).
  const ids: string[] = [];
  for (const c of results.cases) {
    const shown = isCombination(c) ? kinds.combos : kinds.cases;
    if ((shown || c.id === current?.id) && !ids.includes(c.id)) ids.push(c.id);
  }
  const id = current?.id ?? "";
  const { envelope, steps } = stepsOf(results, id);
  // A case whose results are not of its whole load says so wherever it is picked (never shown like a finished one).
  const status = (x: string) => caseStatus(model, results, x);
  const optionText = (x: string) => {
    const s = status(x);
    return s.kind === "finished" ? x : `${x} (${statusText(s)})`;
  };
  const shown = id ? status(id) : null;
  const pick = (c: CaseResult | undefined) => c && setDisplay({ caseId: resultKey(c) });
  const choose = (next: string) => {
    const same = results.cases.filter((c) => c.id === next);
    // Keep Max / Min or the step number where the new one has it.
    pick(same.find((c) => c.step === current?.step) ?? same[0]);
  };
  const stepKind = current?.step === "max" ? "max" : current?.step === "min" ? "min" : "step";
  const stepNumber = typeof current?.step === "number" ? current.step : (steps[0] ?? 1);
  // A case with steps (a pushover) lists each saved step, also when there is only one; their numbers may skip
  // (steps left out), so the arrows go to the next saved step and a number typed to the nearest one.
  const withSteps = !!current?.steps;
  const at = steps.indexOf(stepNumber);
  const goStep = (n: number) => {
    // A history case: any saved row (the time slider's), the nearest number.
    if (timed && table) {
      const i = table.rows.reduce((best, r, j) => (Math.abs(r.number - n) < Math.abs(table.rows[best].number - n) ? j : best), 0);
      return void slide(i);
    }
    const k = steps.reduce((best, s) => (Math.abs(s - n) < Math.abs(best - n) ? s : best), steps[0] ?? 1);
    pick(results.cases.find((c) => c.id === id && c.step === k));
  };
  const goIndex = (i: number) => (timed ? void slide(i) : steps[i] !== undefined && pick(results.cases.find((c) => c.id === id && c.step === steps[i])));
  const table = useStepTable(withSteps ? results : null, withSteps ? id : null);
  const stagedWithSteps = withSteps && current?.steps?.coordinate === "stage";
  const isStaged = stagedWithSteps || (!!id && isStagedCase(model.load_cases.find((c) => c.id === id)));
  const hasStagedView = isStaged || (!!id && chainHasStaged(model, id)) || (!!current && stageResultContext(model, results, current, table).absent !== null);
  const coordinate = !stagedWithSteps && table && stepKind === "step" ? stepCoordinate(table, stepNumber) : null;
  // Staged case with step table: unique saved stages and the current stage's saved rows (for the substep dropdown).
  const savedStages = stagedWithSteps && table
    ? [...new Set(table.rows.filter((r) => steps.includes(r.number)).map((r) => r.stage))]
    : [];
  const curStageRow = stagedWithSteps && table ? table.rows.find((r) => r.number === stepNumber) : undefined;
  const curStage = curStageRow?.stage ?? savedStages[0] ?? 1;
  const curStageRows = stagedWithSteps && table ? table.rows.filter((r) => r.stage === curStage && steps.includes(r.number)) : [];
  const curStageMaxSub = curStageRows.length ? Math.max(...curStageRows.map((r) => r.substep)) : 1;
  const pickStage = (stageNum: number) => {
    if (!table) return;
    const rowsInStage = table.rows.filter((r) => r.stage === stageNum && steps.includes(r.number));
    const target = rowsInStage[rowsInStage.length - 1];
    if (target) pick(results.cases.find((c) => c.id === id && c.step === target.number));
  };
  const stoppedStage = isStaged && current?.stopped ? stageStoppedInfo(model, id, current.stopped, table) : null;
  const lastStageLine = isStaged && !withSteps && !current?.stopped ? stageLastShownText(model, id) : null;
  // The time slider of a history case: every saved row; a row that keeps its values is its result, another is made
  // from the modes (the desktop app) and shown as a transient result. Only the latest move's reply is shown.
  const timed = withSteps && current?.steps?.coordinate === "time" && !!table;
  // Animate on a history case's deformed shape: the player below goes through the steps (its own readout only).
  const played = useStore((s) => s.display.mode === "deformed" && s.display.animateDeformed) && playable(current);
  // A history case offers its steps also with none kept (each made from the modes, or the kept ones in the browser).
  const showSteps = steps.length > 1 || (withSteps && steps.length > 0) || timed;
  const [row, setRow] = useState<number | null>(null);
  const [noRow, setNoRow] = useState(false);
  const latest = useRef(0);
  const shownRow = table && stepKind === "step" ? table.rows.findIndex((r) => r.number === stepNumber) : -1;
  // The row the views show (a step picked anywhere), else the one last slid to.
  const slid = shownRow >= 0 ? shownRow : (row ?? 0);
  // The step box: a history case's every saved row (as the time slider), else the case's listed steps.
  const count = timed && table ? table.rows.length : steps.length;
  const place = timed && table ? slid : at;
  const slide = async (n: number) => {
    const r = table?.rows[n];
    if (!r) return;
    setRow(n);
    setNoRow(false);
    const ask = ++latest.current;
    if (isSnapshot(r)) {
      pick(results.cases.find((c) => c.id === id && c.step === r.number && !c.transient));
      return;
    }
    const s = useStore.getState();
    const i = results.cases.findIndex((c) => c.id === id && c.steps && !c.transient);
    const shape = await backend.stepDisplacements(i, r.number).catch(() => null);
    if (ask !== latest.current) return;
    if (shape) s.putStepView(s.resultsRun, id, r.number, shape);
    else setNoRow(true);
  };
  return (
    <div className="result-case-picker">
      {hasCases && hasCombos && (
        <div className="row checks">
          <label className="check">
            <input type="checkbox" checked={kinds.cases} onChange={(e) => setKinds({ ...kinds, cases: e.target.checked })} /> {t("side.listCases")}
          </label>
          <label className="check">
            <input type="checkbox" checked={kinds.combos} onChange={(e) => setKinds({ ...kinds, combos: e.target.checked })} /> {t("side.listCombos")}
          </label>
        </div>
      )}
      <label className="row">
        <span>{t("side.loadCase")}</span>
        <select aria-label={t("side.resultsCase")} value={id} onChange={(e) => choose(e.target.value)}>
          {ids.map((x) => (
            <option key={x} value={x}>
              {optionText(x)}
            </option>
          ))}
        </select>
      </label>
      {stoppedStage ? (
        <>
          <p className="hint note case-status">{stoppedStage.stoppedLine}</p>
          {/* A case with every stage saved shows what the picker says (Max, Min or a stage), not the last one. */}
          {stoppedStage.shownLine && !withSteps && <p className="hint note stage-shown">{stoppedStage.shownLine}</p>}
        </>
      ) : (
        shown &&
        shown.kind !== "finished" && (
          <p className="hint note case-status">
            {statusText(shown)}
          </p>
        )
      )}
      {lastStageLine && <p className="hint note stage-shown">{lastStageLine}</p>}
      {/* A history case playing (Animate on its deformed shape): one step readout, the player's. */}
      {played && <p className="hint note steps-in-player">{t("side.stepsInPlayer")}</p>}
      {!played && (envelope || showSteps) && (
        <label className="row">
          <span>{t("side.stepKind")}</span>
          <select
            aria-label={t("side.stepKind")}
            value={stepKind}
            onChange={(e) => {
              const v = e.target.value;
              if (v === "step") goStep(stepNumber);
              else pick(results.cases.find((c) => c.id === id && c.step === v));
            }}
          >
            {envelope && <option value="max">{t("col.stepMax")}</option>}
            {envelope && <option value="min">{t("col.stepMin")}</option>}
            {showSteps && <option value="step">{t(stagedWithSteps ? "stg.stageOption" : "side.stepOption")}</option>}
          </select>
        </label>
      )}
      {!played && stagedWithSteps && table && stepKind === "step" && savedStages.length > 0 && (
        <>
          <div className="row step-number stage-picker">
            <span>{t("stg.stageOption")}</span>
            <button aria-label={t("side.stepDown")} disabled={at <= 0} onClick={() => goIndex(at - 1)}>
              ▼
            </button>
            <select aria-label={t("stg.stageOption")} value={curStage} onChange={(e) => pickStage(Number(e.target.value))}>
              {savedStages.map((s) => (
                <option key={s} value={s}>
                  {stageOptionLabel({ model, caseId: id, table, stageNum: s })}
                </option>
              ))}
            </select>
            <button aria-label={t("side.stepUp")} disabled={at < 0 || at >= steps.length - 1} onClick={() => goIndex(at + 1)}>
              ▲
            </button>
          </div>
          {curStageRows.length > 1 && (
            <label className="row stage-substep">
              <span>{t("stg.stageSubstep")}</span>
              <select aria-label={t("stg.stageSubstep")} value={stepNumber} onChange={(e) => goStep(Number(e.target.value))}>
                {curStageRows.map((r) => (
                  <option key={r.number} value={r.number}>
                    {r.substep === 0 ? t("stg.substepStart") : t("stg.substepOf", { step: r.substep, total: curStageMaxSub })}
                  </option>
                ))}
              </select>
            </label>
          )}
        </>
      )}
      {!played && !stagedWithSteps && showSteps && stepKind === "step" && (
        <div className="row step-number">
          <span>{t("side.stepNumber")}</span>
          <button aria-label={t("side.stepDown")} disabled={place <= 0} onClick={() => goIndex(place - 1)}>
            ▼
          </button>
          <input
            aria-label={t("side.stepNumber")}
            type="number"
            min={timed && table ? table.rows[0]?.number : steps[0]}
            max={timed && table ? table.rows[table.rows.length - 1]?.number : steps[steps.length - 1]}
            value={stepNumber}
            onChange={(e) => goStep(Math.round(Number(e.target.value)))}
            style={{ width: 60 }}
          />
          <button aria-label={t("side.stepUp")} disabled={place < 0 || place >= count - 1} onClick={() => goIndex(place + 1)}>
            ▲
          </button>
          <span className="hint">{t("side.stepOf", { n: count })}</span>
          {coordinate && <span className="hint step-at">{t(coordinate.key, { v: coordinate.value })}</span>}
        </div>
      )}
      {!played && timed && table && (
        <label className="row time-slider">
          <span>{t("side.timeSlider")}</span>
          <input
            type="range"
            aria-label={t("side.timeSlider")}
            min={0}
            max={table.rows.length - 1}
            value={slid}
            onChange={(e) => void slide(Number(e.target.value))}
          />
          <span className="hint">{t("side.stepTime", { v: String(Number((table.rows[slid]?.time ?? 0).toPrecision(6))) })}</span>
        </label>
      )}
      {!played && timed && noRow && <p className="hint note">{t("side.timeSliderKept")}</p>}
      {hasStagedView && (
        <label className="check stage-hide-absent">
          <input
            type="checkbox"
            checked={hideAbsentStages}
            onChange={(e) => setDisplay({ hideAbsentStages: e.target.checked })}
          />{" "}
          {t("stg.hideAbsent")}
        </label>
      )}
    </div>
  );
}
