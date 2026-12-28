// The app's words for how an acceptance check ended: its status, and why a check found nothing to check.

import { t, type Key } from "../i18n";
import type { CheckStatus, Id, NothingToCheck } from "../model/types";

const STATUS: Record<CheckStatus, Key> = {
  ok: "acc.status.ok",
  nothing_to_check: "acc.status.nothingToCheck",
  stopped: "acc.status.stopped",
  did_not_finish: "acc.status.didNotFinish",
};

export const accStatusLabel = (status: string): string => (Object.hasOwn(STATUS, status) ? t(STATUS[status as CheckStatus]) : status);

/** The reasons the app has words for. */
const REASONS = new Set(["no-limit", "no-limits", "information-only", "information-only-limits", "no-stories", "no-drifts", "no-forces", "no-records"]);

/** Why there was nothing to check: the app's words, or the engine's own for a reason the app does not know. */
export const nothingText = (why?: NothingToCheck, limitState: Id = ""): string =>
  !why ? "" : REASONS.has(why.code) ? t(`acc.why.${why.code}` as Key, { ls: limitState }) : why.text;
