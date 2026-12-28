// Localized display labels for construction stage results (kept out of `model/` to respect layer boundaries).

import { t } from "../i18n";
import {
  isStagedCase,
  modelStagesMatch,
  parseStoppedStage,
  stageDayAt,
  stageDisplayName,
} from "../model/stages";
import type { Id, Model, StepRow, StepTable } from "../model/types";

/** Format a day count cleanly (e.g. 0, 30, 90, 14.5). */
function fmtDay(d: number): string {
  return String(Number(d.toPrecision(6)));
}

/** Formats a stage name with its optional day: `"L3, day 90"` or `"L3"`. */
export function formatStageWithDay(stageName: string, day: number | null): string {
  return day !== null ? t("stg.labelWithDay", { stage: stageName, day: fmtDay(day) }) : stageName;
}

/**
 * ONE function for the label of a saved result of a staged case:
 * `"L3, day 90"` or, when that stage has multiple saved steps, `"L3, day 90, step 2 of 4"`.
 * When no stage has days (or the model was edited after the run), no day is shown.
 * When any row in the step table carries `time > 0`, `row.time` is used directly as the days passed.
 */
export function stageStepLabel(opts: {
  model?: Model | null;
  caseId: Id;
  table: StepTable;
  stepNumber: number;
}): string {
  const { model, caseId, table, stepNumber } = opts;
  const row: StepRow | undefined = table.rows.find((r) => r.number === stepNumber);
  if (!row) return String(stepNumber);
  const stageIdx = row.stage - 1;
  const matched = modelStagesMatch(model, caseId, table.stages);
  const stageName =
    table.stages?.[stageIdx] ?? (matched?.[stageIdx] ? stageDisplayName(matched[stageIdx], stageIdx) : `Stage ${row.stage}`);
  const hasTableTime = table.rows.some((r) => r.time > 0);
  const day = hasTableTime ? row.time : stageDayAt(matched, stageIdx);
  const base = formatStageWithDay(stageName, day);
  const stageRows = table.rows.filter((r) => r.stage === row.stage);
  if (stageRows.length > 1) {
    const total = Math.max(...stageRows.map((r) => r.substep));
    return t("stg.labelWithStep", { base, step: row.substep, total });
  }
  return base;
}

/** Label of 1-based stage `stageNum` in the stage dropdown: `"L3, day 90"` or `"L3"`. */
export function stageOptionLabel(opts: {
  model?: Model | null;
  caseId: Id;
  table: StepTable;
  stageNum: number;
}): string {
  const { model, caseId, table, stageNum } = opts;
  const stageIdx = stageNum - 1;
  const matched = modelStagesMatch(model, caseId, table.stages);
  const stageName =
    table.stages?.[stageIdx] ?? (matched?.[stageIdx] ? stageDisplayName(matched[stageIdx], stageIdx) : `Stage ${stageNum}`);
  const hasTableTime = table.rows.some((r) => r.time > 0);
  const stageRows = table.rows.filter((r) => r.stage === stageNum);
  const lastRow = stageRows[stageRows.length - 1];
  const day = hasTableTime && lastRow ? lastRow.time : stageDayAt(matched, stageIdx);
  return formatStageWithDay(stageName, day);
}

/** One line for a staged case saved with `"last"` (no step table, not stopped): `"Shown: the end of stage L5 (day 90)"`. */
export function stageLastShownText(model: Model | null | undefined, caseId: Id): string | null {
  const lc = model?.load_cases.find((c) => c.id === caseId);
  if (!lc || !isStagedCase(lc)) return null;
  const stages = lc.nonlinear!.stages!;
  if (!stages.length) return null;
  const lastIdx = stages.length - 1;
  const name = stageDisplayName(stages[lastIdx], lastIdx);
  const day = stageDayAt(stages, lastIdx);
  return t("stg.shownEnd", { stage: formatStageWithDay(name, day) });
}

export interface StageStoppedInfo {
  stoppedLine: string;
  shownLine: string;
  /** 0-based index of the stage that stopped, or null if unmatched. */
  stoppedStageIndex: number | null;
  /** 0-based index of the stage whose results are shown (`-1` when stopped in the first stage so nothing is built, `null` if unknown). */
  shownStageIndex: number | null;
}

/**
 * Formats a staged case's `stopped` text into the two picker lines:
 *   - `"Stopped in stage L3: ..."`
 *   - `"Shown: the end of stage L2."` (or `"Shown: no load, nothing is built."` when stopped in the first stage)
 */
export function stageStoppedInfo(
  model: Model | null | undefined,
  caseId: Id,
  stopped: string,
  table?: StepTable | null,
): StageStoppedInfo {
  const parsed = parseStoppedStage(model, caseId, stopped, table);
  if (parsed.stoppedStageIndex !== null && parsed.stoppedStageName !== null) {
    const stoppedLine = parsed.reason
      ? t("stg.stoppedIn", { stage: parsed.stoppedStageName, reason: parsed.reason })
      : t("stg.stoppedInNoReason", { stage: parsed.stoppedStageName });
    if (parsed.shownStageIndex === -1) {
      return { stoppedLine, shownLine: t("stg.shownNothing"), stoppedStageIndex: 0, shownStageIndex: -1 };
    }
    const prevName = parsed.shownStageName ?? "";
    const matched = modelStagesMatch(model, caseId, table?.stages);
    const prevDay = parsed.shownStageIndex !== null ? stageDayAt(matched, parsed.shownStageIndex) : null;
    const shownLine = prevName ? t("stg.shownEndPeriod", { stage: formatStageWithDay(prevName, prevDay) }) : "";
    return {
      stoppedLine,
      shownLine,
      stoppedStageIndex: parsed.stoppedStageIndex,
      shownStageIndex: parsed.shownStageIndex,
    };
  }
  if (parsed.stoppedStageName !== null && parsed.reason) {
    return {
      stoppedLine: t("stg.stoppedIn", { stage: parsed.stoppedStageName, reason: parsed.reason }),
      shownLine: "",
      stoppedStageIndex: null,
      shownStageIndex: null,
    };
  }
  return { stoppedLine: stopped, shownLine: "", stoppedStageIndex: null, shownStageIndex: null };
}
