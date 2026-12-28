// The case status as the windows say it (model/caseStatus.ts decides it): one text for the results picker, the
// tables' case list, the explorer and Load Cases to Run.

import { t } from "../i18n";
import { caseStatus, type CaseStatus } from "../model/caseStatus";
import type { CaseResult, Model, Results, StepTable } from "../model/types";
import { resultLabel } from "../scene/buildResultsScene";
import { cachedStepTable } from "./stepTables";

/** A stopped case's level, rounded down to two decimals so that a stop never reads as the whole load (0.999: 0.99). */
export const levelText = (level: number) => (Math.floor(level * 100 + 1e-9) / 100).toFixed(2);

export function statusText(s: CaseStatus): string {
  switch (s.kind) {
    case "finished":
      return t("rc.finished");
    case "stopped":
      return t("cs.stopped", { level: levelText(s.level) });
    case "stoppedEarly":
      return t("cs.stoppedEarly", { reason: s.reason });
    case "afterStopped":
      return t(s.how === "continues" ? "cs.continues" : s.how === "stiffness" ? "cs.stiffness" : "cs.combination", { via: s.via });
    case "notConverged":
      return t("cs.notConverged");
    case "failed":
      return t("cs.failed", { reason: s.reason });
    case "leftOut":
      return t("cs.leftOut", { via: s.via });
    case "notRun":
      return t("rc.notRun");
  }
}

/** A result's label, with its status when its results are not of its whole load: "NL1 (Stopped at 0.62 of its load)". */
export function labelWithStatus(m: Model, r: Results, c: CaseResult, table?: StepTable | null): string {
  const s = caseStatus(m, r, c.id);
  const lbl = resultLabel(c, m, table ?? cachedStepTable(r, c.id));
  return s.kind === "finished" ? lbl : `${lbl} (${statusText(s)})`;
}
