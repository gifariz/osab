// The result shown: which kinds of results are listed (load cases, combinations), then the case or
// combination, then Max / Min / Step where it has more than one value, then the step number.

import { useState } from "react";

import { t } from "../i18n";
import type { CaseResult, Results } from "../model/types";
import { caseOf, resultKey } from "../scene/buildResultsScene";
import { useStore } from "../state/store";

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
  const pick = (c: CaseResult | undefined) => c && setDisplay({ caseId: resultKey(c) });
  const choose = (next: string) => {
    const same = results.cases.filter((c) => c.id === next);
    // Keep Max / Min or the step number where the new one has it.
    pick(same.find((c) => c.step === current?.step) ?? same[0]);
  };
  const stepKind = current?.step === "max" ? "max" : current?.step === "min" ? "min" : "step";
  const stepNumber = typeof current?.step === "number" ? current.step : (steps[0] ?? 1);
  const goStep = (n: number) => {
    const k = Math.min(Math.max(n, steps[0] ?? 1), steps[steps.length - 1] ?? 1);
    pick(results.cases.find((c) => c.id === id && c.step === k));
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
              {x}
            </option>
          ))}
        </select>
      </label>
      {(envelope || steps.length > 1) && (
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
            {steps.length > 1 && <option value="step">{t("side.stepOption")}</option>}
          </select>
        </label>
      )}
      {steps.length > 1 && stepKind === "step" && (
        <div className="row step-number">
          <span>{t("side.stepNumber")}</span>
          <button aria-label={t("side.stepDown")} disabled={stepNumber <= steps[0]} onClick={() => goStep(stepNumber - 1)}>
            ▼
          </button>
          <input
            aria-label={t("side.stepNumber")}
            type="number"
            min={steps[0]}
            max={steps[steps.length - 1]}
            value={stepNumber}
            onChange={(e) => goStep(Math.round(Number(e.target.value)))}
            style={{ width: 60 }}
          />
          <button aria-label={t("side.stepUp")} disabled={stepNumber >= steps[steps.length - 1]} onClick={() => goStep(stepNumber + 1)}>
            ▲
          </button>
          <span className="hint">{t("side.stepOf", { n: steps.length })}</span>
        </div>
      )}
    </div>
  );
}
