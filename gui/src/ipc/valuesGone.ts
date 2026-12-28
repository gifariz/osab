import { BackendError } from "./backend";
import { t } from "../i18n";

/** What to say when values of the results shown cannot be given: other results lie in their folder now, or they are gone. */
export const valuesGone = (e: unknown): string => (e instanceof BackendError && e.report.kind === "results_replaced" ? e.message : t("msg.caseGone"));
