// Define > Acceptance: ordered limit states and acceptance checks over record sets' mean combinations.
// Editing here changes no analysis result (`acceptance.set` has affects: "acceptance"), and acceptance tables
// recompute against the edited model automatically.

import { Fragment, useRef, useState } from "react";

import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import {
  type AcceptanceEdit,
  FORCE_NAMES,
  LINK_DIRECTIONS,
  limitStateUsers,
  modelPierIds,
  modelStoryIds,
  recordSetMeanCombos,
} from "../../model/ops";
import type {
  AcceptanceCheck,
  CapacitySpec,
  FactorOn,
  ForceTarget,
  Id,
  LimitState,
  Model,
  PierCapacity,
} from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { Dialog, parseNumber } from "../Dialog";
import { EmptyListHint } from "./EmptyListHint";
import { runInForm } from "./runInForm";

const close = () => useStore.getState().openDialog(null);

export interface DraftLimitState {
  key: number;
  origId: Id | null;
  orig: LimitState | null;
  id: string;
  extra: Record<string, unknown>;
}

export interface DraftPierRow {
  key: number;
  pier: string;
  story: string;
  capacityText: string;
  origCapacityText: string;
  origCapacity: CapacitySpec | null;
}

export interface DraftTargetRow {
  key: number;
  kind: "link" | "frame" | "wall";
  element: string;
  directionOrForce: string;
  stationText: string;
  capacityText: string;
  origCapacityText: string;
  origCapacity: CapacitySpec | null;
  origTarget: ForceTarget | null;
}

export interface DraftCheck {
  key: number;
  orig: AcceptanceCheck | null;
  origLimitText: string;
  origGammaText: string;
  origPhiText: string;
  id: string;
  quantity: "story_drift" | "components" | "force" | "capacity";
  limit: string;
  atEnd: boolean;
  /** Row key in `limitStates` when linked to a defined limit state; null for raw/unknown ids or non-component checks. */
  lsKey: number | null;
  /** Fallback text only when `lsKey` is null (e.g. an unknown limit_state from a file). */
  limit_state: string;
  /** Force-check fields. */
  force: string;
  pierAt: "" | "top" | "bottom";
  gamma: string;
  phi: string;
  factorOn: "" | FactorOn;
  piers: DraftPierRow[];
  targets: DraftTargetRow[];
  over: string;
  statistic: "mean" | "max";
  extra: Record<string, unknown>;
}

export interface AcceptanceDraft {
  limitStates: DraftLimitState[];
  checks: DraftCheck[];
}

const KNOWN_CHECK_KEYS = new Set([
  "id",
  "quantity",
  "at",
  "limit",
  "limit_state",
  "force",
  "gamma",
  "phi",
  "factor_on",
  "piers",
  "targets",
  "over",
  "statistic",
]);

function extraOf(obj: Record<string, unknown>, skip: Set<string>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(obj)) {
    if (!skip.has(k) && v !== undefined) out[k] = v;
  }
  return out;
}

function capacityToText(cap: CapacitySpec | undefined): string {
  if (typeof cap === "number") return inputNumber(cap);
  if (cap && typeof cap === "object" && "from" in cap) return `from:${cap.from}`;
  return "";
}

function resolveCapacity(text: string, origText: string, origCap: CapacitySpec | null): CapacitySpec {
  if (origCap !== null && text === origText) return origCap;
  const trimmed = text.trim();
  if (trimmed.startsWith("from:")) return { from: trimmed.slice(5).trim() };
  return parseNumber(trimmed) ?? Number.NaN;
}

/**
 * Parses spreadsheet-pasted pier capacity rows (`pier\tstory\tcapacity` or comma/semicolon-separated).
 * Skips blank lines and an optional header row whose third column is not a number.
 */
export function parsePierPaste(text: string): { pier: string; story: string; capacityText: string }[] {
  const lines = text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const out: { pier: string; story: string; capacityText: string }[] = [];
  for (let i = 0; i < lines.length; i++) {
    const parts = lines[i].includes("\t")
      ? lines[i].split("\t")
      : lines[i].includes(";")
        ? lines[i].split(";")
        : lines[i].split(",");
    if (parts.length < 3) continue;
    const pier = parts[0].trim();
    const story = parts[1].trim();
    const capacityText = parts[2].trim();
    if (i === 0 && parseNumber(capacityText) === null && !capacityText.startsWith("from:")) {
      // Header row (e.g. "Pier\tStory\tCapacity").
      continue;
    }
    if (pier || story || capacityText) out.push({ pier, story, capacityText });
  }
  return out;
}

export function resolveCheckLimitState(check: DraftCheck, limitStates: DraftLimitState[]): string {
  if (check.quantity !== "components") return "";
  if (check.lsKey !== null) {
    const row = limitStates.find((r) => r.key === check.lsKey);
    return row ? row.id : "";
  }
  return check.limit_state;
}

export function initAcceptanceDraft(model: Pick<Model, "limit_states" | "acceptance">): {
  draft: AcceptanceDraft;
  nextKey: number;
} {
  let k = 1;
  const idToKey = new Map<string, number>();
  const limitStates: DraftLimitState[] = (model.limit_states ?? []).map((ls) => {
    const rowKey = k++;
    if (!idToKey.has(ls.id)) idToKey.set(ls.id, rowKey);
    return {
      key: rowKey,
      origId: ls.id,
      orig: ls,
      id: ls.id,
      extra: extraOf(ls as unknown as Record<string, unknown>, new Set(["id"])),
    };
  });

  const checks: DraftCheck[] = (model.acceptance?.checks ?? []).map((ch) => {
    const isComp = ch.quantity === "components";
    const isForce = ch.quantity === "force";
    const isCap = ch.quantity === "capacity";
    const hasFactors = isForce || isCap;
    const limitText = !isComp && !hasFactors && ch.limit !== undefined ? inputNumber(ch.limit) : "";
    const gammaText = hasFactors && ch.gamma !== undefined ? inputNumber(ch.gamma) : "";
    const phiText = hasFactors && ch.phi !== undefined ? inputNumber(ch.phi) : "";
    const matchedKey = isComp && ch.limit_state !== undefined ? (idToKey.get(ch.limit_state) ?? null) : null;
    const piers: DraftPierRow[] = isForce
      ? (ch.piers ?? []).map((p) => {
          const capText = capacityToText(p.capacity);
          return {
            key: k++,
            pier: p.pier,
            story: p.story,
            capacityText: capText,
            origCapacityText: capText,
            origCapacity: p.capacity,
          };
        })
      : [];
    const targets: DraftTargetRow[] = isForce
      ? (ch.targets ?? []).map((tg) => {
          const capText = capacityToText(tg.capacity);
          if ("link" in tg) {
            return {
              key: k++,
              kind: "link",
              element: tg.link,
              directionOrForce: tg.direction,
              stationText: "",
              capacityText: capText,
              origCapacityText: capText,
              origCapacity: tg.capacity,
              origTarget: tg,
            };
          }
          if ("frame" in tg) {
            return {
              key: k++,
              kind: "frame",
              element: tg.frame,
              directionOrForce: tg.force,
              stationText: String(tg.station),
              capacityText: capText,
              origCapacityText: capText,
              origCapacity: tg.capacity,
              origTarget: tg,
            };
          }
          return {
            key: k++,
            kind: "wall",
            element: tg.wall,
            directionOrForce: tg.force,
            stationText: "",
            capacityText: capText,
            origCapacityText: capText,
            origCapacity: tg.capacity,
            origTarget: tg,
          };
        })
      : [];
    return {
      key: k++,
      orig: ch,
      origLimitText: limitText,
      origGammaText: gammaText,
      origPhiText: phiText,
      id: ch.id,
      quantity: isCap ? "capacity" : isForce ? "force" : isComp ? "components" : "story_drift",
      limit: limitText,
      atEnd: !isComp && !hasFactors && ch.at === "end",
      lsKey: matchedKey,
      limit_state: isComp && matchedKey === null ? (ch.limit_state ?? "") : "",
      force: isForce ? (ch.force ?? "") : "",
      pierAt: isForce && (ch.at === "top" || ch.at === "bottom") ? ch.at : "",
      gamma: gammaText,
      phi: phiText,
      factorOn: hasFactors && (ch.factor_on === "earthquake" || ch.factor_on === "total") ? ch.factor_on : "",
      piers,
      targets,
      over: ch.over ?? "",
      statistic: ch.statistic === "max" ? "max" : "mean",
      extra: extraOf(ch as unknown as Record<string, unknown>, KNOWN_CHECK_KEYS),
    };
  });

  return { draft: { limitStates, checks }, nextKey: k };
}

export function renameDraftLimitState(draft: AcceptanceDraft, index: number, nextId: string): AcceptanceDraft {
  return {
    limitStates: draft.limitStates.map((r, i) => (i === index ? { ...r, id: nextId } : r)),
    checks: draft.checks,
  };
}

function buildPiersPayload(rows: DraftPierRow[]): PierCapacity[] {
  return rows.map((p) => ({
    pier: p.pier,
    story: p.story,
    capacity: resolveCapacity(p.capacityText, p.origCapacityText, p.origCapacity),
  }));
}

function buildTargetsPayload(rows: DraftTargetRow[]): ForceTarget[] {
  return rows.map((tg) => {
    const cap = resolveCapacity(tg.capacityText, tg.origCapacityText, tg.origCapacity);
    if (tg.kind === "link") {
      return { link: tg.element, direction: tg.directionOrForce, capacity: cap };
    }
    if (tg.kind === "frame") {
      const station = parseNumber(tg.stationText) ?? Number.NaN;
      return { frame: tg.element, station, force: tg.directionOrForce, capacity: cap };
    }
    return { wall: tg.element, force: tg.directionOrForce, capacity: cap };
  });
}

function rebuildCheckWithOrder(
  orig: AcceptanceCheck,
  next: AcceptanceCheck,
): AcceptanceCheck {
  const out: Record<string, unknown> = {};
  const nextRec = next as unknown as Record<string, unknown>;
  for (const [k, v] of Object.entries(orig as unknown as Record<string, unknown>)) {
    if (v === undefined) continue;
    if (KNOWN_CHECK_KEYS.has(k)) {
      if (nextRec[k] !== undefined) out[k] = nextRec[k];
    } else {
      out[k] = v;
    }
  }
  for (const [k, v] of Object.entries(nextRec)) {
    if (v !== undefined && !(k in out)) out[k] = v;
  }
  return out as unknown as AcceptanceCheck;
}

export function buildAcceptanceEdit(draft: AcceptanceDraft): AcceptanceEdit {
  const lsPayload: LimitState[] = draft.limitStates.map((r) => {
    if (r.orig) {
      if (r.id === r.orig.id) return r.orig;
      return { ...(r.orig as unknown as Record<string, unknown>), id: r.id } as unknown as LimitState;
    }
    return { ...r.extra, id: r.id };
  });

  const renames: Record<Id, Id> = {};
  for (const r of draft.limitStates) {
    if (r.origId !== null && r.origId !== r.id) renames[r.origId] = r.id;
  }

  const checksPayload: AcceptanceCheck[] = draft.checks.map((r) => {
    const lsId = resolveCheckLimitState(r, draft.limitStates);
    if (r.quantity === "story_drift") {
      const unchangedLimit =
        r.orig !== null && r.orig.quantity === "story_drift" && r.orig.limit !== undefined && r.limit === r.origLimitText;
      const limitVal = unchangedLimit ? r.orig!.limit! : (parseNumber(r.limit) ?? Number.NaN);
      if (
        r.orig &&
        r.orig.quantity === "story_drift" &&
        r.id === r.orig.id &&
        unchangedLimit &&
        r.atEnd === (r.orig.at === "end") &&
        r.over === (r.orig.over ?? "") &&
        r.statistic === (r.orig.statistic === "max" ? "max" : "mean")
      ) {
        return r.orig;
      }
      const built: AcceptanceCheck = {
        id: r.id,
        quantity: "story_drift",
        limit: limitVal,
        ...(r.atEnd ? { at: "end" as const } : {}),
        over: r.over,
        statistic: r.statistic,
        ...r.extra,
      };
      return r.orig ? rebuildCheckWithOrder(r.orig, built) : built;
    }

    if (r.quantity === "components") {
      if (
        r.orig &&
        r.orig.quantity === "components" &&
        r.id === r.orig.id &&
        lsId === (r.orig.limit_state ?? "") &&
        r.over === (r.orig.over ?? "") &&
        r.statistic === (r.orig.statistic === "max" ? "max" : "mean")
      ) {
        return r.orig;
      }
      const built: AcceptanceCheck = {
        id: r.id,
        quantity: "components",
        limit_state: lsId,
        over: r.over,
        statistic: r.statistic,
        ...r.extra,
      };
      return r.orig ? rebuildCheckWithOrder(r.orig, built) : built;
    }

    if (r.quantity === "capacity") {
      const unchangedGamma = r.orig !== null && r.orig.quantity === "capacity" && r.gamma === r.origGammaText;
      const gammaVal =
        r.gamma.trim() === ""
          ? undefined
          : unchangedGamma
            ? r.orig!.gamma
            : (parseNumber(r.gamma) ?? Number.NaN);
      const unchangedPhi = r.orig !== null && r.orig.quantity === "capacity" && r.phi === r.origPhiText;
      const phiVal =
        r.phi.trim() === ""
          ? undefined
          : unchangedPhi
            ? r.orig!.phi
            : (parseNumber(r.phi) ?? Number.NaN);
      const factorOnVal = r.factorOn || undefined;

      if (
        r.orig &&
        r.orig.quantity === "capacity" &&
        r.id === r.orig.id &&
        unchangedGamma &&
        unchangedPhi &&
        (factorOnVal ?? undefined) === (r.orig.factor_on ?? undefined) &&
        r.over === (r.orig.over ?? "") &&
        r.statistic === (r.orig.statistic === "max" ? "max" : "mean")
      ) {
        return r.orig;
      }

      const built: AcceptanceCheck = {
        id: r.id,
        quantity: "capacity",
        ...(gammaVal !== undefined ? { gamma: gammaVal } : {}),
        ...(phiVal !== undefined ? { phi: phiVal } : {}),
        ...(factorOnVal ? { factor_on: factorOnVal } : {}),
        over: r.over,
        statistic: r.statistic,
        ...r.extra,
      };
      return r.orig ? rebuildCheckWithOrder(r.orig, built) : built;
    }

    // quantity === "force"
    const unchangedGamma = r.orig !== null && r.orig.quantity === "force" && r.gamma === r.origGammaText;
    const gammaVal =
      r.gamma.trim() === ""
        ? undefined
        : unchangedGamma
          ? r.orig!.gamma
          : (parseNumber(r.gamma) ?? Number.NaN);
    const unchangedPhi = r.orig !== null && r.orig.quantity === "force" && r.phi === r.origPhiText;
    const phiVal =
      r.phi.trim() === ""
        ? undefined
        : unchangedPhi
          ? r.orig!.phi
          : (parseNumber(r.phi) ?? Number.NaN);
    const piersPayload = buildPiersPayload(r.piers);
    const targetsPayload = buildTargetsPayload(r.targets);
    const forceVal = r.force || undefined;
    const atVal = r.pierAt || undefined;
    const factorOnVal = r.factorOn || undefined;

    if (
      r.orig &&
      r.orig.quantity === "force" &&
      r.id === r.orig.id &&
      (forceVal ?? undefined) === (r.orig.force ?? undefined) &&
      (atVal ?? undefined) === (r.orig.at ?? undefined) &&
      unchangedGamma &&
      unchangedPhi &&
      (factorOnVal ?? undefined) === (r.orig.factor_on ?? undefined) &&
      r.over === (r.orig.over ?? "") &&
      r.statistic === (r.orig.statistic === "max" ? "max" : "mean") &&
      JSON.stringify(piersPayload) === JSON.stringify(r.orig.piers ?? []) &&
      JSON.stringify(targetsPayload) === JSON.stringify(r.orig.targets ?? [])
    ) {
      return r.orig;
    }

    const built: AcceptanceCheck = {
      id: r.id,
      quantity: "force",
      ...(forceVal ? { force: forceVal } : {}),
      ...(atVal ? { at: atVal } : {}),
      ...(gammaVal !== undefined ? { gamma: gammaVal } : {}),
      ...(phiVal !== undefined ? { phi: phiVal } : {}),
      ...(factorOnVal ? { factor_on: factorOnVal } : {}),
      ...(piersPayload.length > 0 ? { piers: piersPayload } : {}),
      ...(targetsPayload.length > 0 ? { targets: targetsPayload } : {}),
      over: r.over,
      statistic: r.statistic,
      ...r.extra,
    };
    return r.orig ? rebuildCheckWithOrder(r.orig, built) : built;
  });

  return {
    limit_states: lsPayload,
    checks: checksPayload,
    ...(Object.keys(renames).length ? { renames } : {}),
  };
}

/** Define > Acceptance… */
export function AcceptanceDialog() {
  const model = useStore((s) => s.model);
  const meanCombos = recordSetMeanCombos(model);
  const pierIds = modelPierIds(model);
  const storyIds = modelStoryIds(model);
  const linkIds = (model.links ?? []).map((l) => l.id);
  const frameIds = (model.frames ?? []).map((f) => f.id);

  const initialRef = useRef<{ draft: AcceptanceDraft; nextKey: number } | null>(null);
  if (initialRef.current === null) initialRef.current = initAcceptanceDraft(model);
  const nextKey = useRef(initialRef.current.nextKey);
  const key = () => nextKey.current++;

  const [draft, setDraft] = useState<AcceptanceDraft>(() => initialRef.current!.draft);
  const [pasteOpen, setPasteOpen] = useState<number | null>(null);
  const [pasteText, setPasteText] = useState("");
  const [error, setError] = useState("");

  const { limitStates, checks } = draft;

  const addLimitState = () => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      limitStates: [...prev.limitStates, { key: key(), origId: null, orig: null, id: "", extra: {} }],
    }));
  };

  const renameLimitState = (index: number, nextId: string) => {
    setError("");
    setDraft((prev) => renameDraftLimitState(prev, index, nextId));
  };

  const moveLimitState = (index: number, delta: -1 | 1) => {
    setError("");
    const target = index + delta;
    if (target < 0 || target >= limitStates.length) return;
    setDraft((prev) => {
      const next = [...prev.limitStates];
      const [item] = next.splice(index, 1);
      next.splice(target, 0, item);
      return { ...prev, limitStates: next };
    });
  };

  const deleteLimitState = (index: number) => {
    const row = limitStates[index];
    if (!row) return;
    const draftChecksAsModel: AcceptanceCheck[] = checks.map((c) => ({
      id: c.id,
      quantity: c.quantity,
      over: c.over,
      statistic: c.statistic,
      ...(c.quantity === "components" ? { limit_state: resolveCheckLimitState(c, limitStates) } : {}),
    }));
    const users: string[] = [];
    const addUsers = (list: string[]) => {
      for (const u of list) if (!users.includes(u)) users.push(u);
    };
    if (row.origId !== null) addUsers(limitStateUsers(model, row.origId, draftChecksAsModel));
    for (const c of checks) {
      if (c.quantity !== "components") continue;
      if (c.lsKey === row.key || (row.id.length > 0 && resolveCheckLimitState(c, limitStates) === row.id)) {
        addUsers([c.id || "(check)"]);
      }
    }
    if (users.length > 0) {
      setError(t("err.limitStateInUse", { id: row.id || row.origId || "", list: users.join(", ") }));
      return;
    }
    setError("");
    setDraft((prev) => ({ ...prev, limitStates: prev.limitStates.filter((_, i) => i !== index) }));
  };

  const addCheck = () => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: [
        ...prev.checks,
        {
          key: key(),
          orig: null,
          origLimitText: "",
          origGammaText: "",
          origPhiText: "",
          id: "",
          quantity: "story_drift",
          limit: "",
          atEnd: false,
          lsKey: null,
          limit_state: "",
          force: "",
          pierAt: "",
          gamma: "",
          phi: "",
          factorOn: "",
          piers: [],
          targets: [],
          over: meanCombos[0] ?? "",
          statistic: "mean",
          extra: {},
        },
      ],
    }));
  };

  const updateCheck = (index: number, patch: Partial<DraftCheck>) => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) => {
        if (i !== index) return c;
        const next = { ...c, ...patch };
        if (patch.quantity === "components" && c.quantity !== "components") {
          next.limit = "";
          next.atEnd = false;
          if (next.lsKey === null && !next.limit_state) {
            next.lsKey = prev.limitStates[0]?.key ?? null;
          }
        } else if (patch.quantity === "story_drift" && c.quantity !== "story_drift") {
          next.lsKey = null;
          next.limit_state = "";
        } else if (patch.quantity === "force" && c.quantity !== "force") {
          next.limit = "";
          next.atEnd = false;
          next.lsKey = null;
          next.limit_state = "";
          if (!next.force) next.force = "V2";
          if (!next.pierAt) next.pierAt = "bottom";
        } else if (patch.quantity === "capacity" && c.quantity !== "capacity") {
          next.limit = "";
          next.atEnd = false;
          next.lsKey = null;
          next.limit_state = "";
          next.force = "";
          next.pierAt = "";
          next.piers = [];
          next.targets = [];
        }
        return next;
      }),
    }));
  };

  const deleteCheck = (index: number) => {
    setError("");
    setDraft((prev) => ({ ...prev, checks: prev.checks.filter((_, i) => i !== index) }));
  };

  const addPierRow = (checkIdx: number) => {
    setError("");
    const row: DraftPierRow = {
      key: key(),
      pier: pierIds[0] ?? "",
      story: storyIds[storyIds.length - 1] ?? "",
      capacityText: "",
      origCapacityText: "",
      origCapacity: null,
    };
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) => (i === checkIdx ? { ...c, piers: [...c.piers, row] } : c)),
    }));
  };

  const updatePierRow = (checkIdx: number, pierIdx: number, patch: Partial<DraftPierRow>) => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) =>
        i === checkIdx
          ? { ...c, piers: c.piers.map((p, j) => (j === pierIdx ? { ...p, ...patch } : p)) }
          : c,
      ),
    }));
  };

  const deletePierRow = (checkIdx: number, pierIdx: number) => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) =>
        i === checkIdx ? { ...c, piers: c.piers.filter((_, j) => j !== pierIdx) } : c,
      ),
    }));
  };

  const applyPastedPiers = (checkIdx: number, rawText: string) => {
    const parsed = parsePierPaste(rawText);
    if (parsed.length === 0) return;
    setError("");
    const newRows: DraftPierRow[] = parsed.map((p) => ({
      key: key(),
      pier: p.pier,
      story: p.story,
      capacityText: p.capacityText,
      origCapacityText: "",
      origCapacity: null,
    }));
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) => (i === checkIdx ? { ...c, piers: [...c.piers, ...newRows] } : c)),
    }));
    setPasteOpen(null);
    setPasteText("");
  };

  const addTargetRow = (checkIdx: number, kind: "link" | "frame") => {
    setError("");
    const row: DraftTargetRow =
      kind === "link"
        ? {
            key: key(),
            kind: "link",
            element: linkIds[0] ?? "",
            directionOrForce: "U1",
            stationText: "",
            capacityText: "",
            origCapacityText: "",
            origCapacity: null,
            origTarget: null,
          }
        : {
            key: key(),
            kind: "frame",
            element: frameIds[0] ?? "",
            directionOrForce: "V2",
            stationText: "0",
            capacityText: "",
            origCapacityText: "",
            origCapacity: null,
            origTarget: null,
          };
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) => (i === checkIdx ? { ...c, targets: [...c.targets, row] } : c)),
    }));
  };

  const updateTargetRow = (checkIdx: number, targetIdx: number, patch: Partial<DraftTargetRow>) => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) =>
        i === checkIdx
          ? { ...c, targets: c.targets.map((tg, j) => (j === targetIdx ? { ...tg, ...patch } : tg)) }
          : c,
      ),
    }));
  };

  const deleteTargetRow = (checkIdx: number, targetIdx: number) => {
    setError("");
    setDraft((prev) => ({
      ...prev,
      checks: prev.checks.map((c, i) =>
        i === checkIdx ? { ...c, targets: c.targets.filter((_, j) => j !== targetIdx) } : c,
      ),
    }));
  };

  const apply = (): boolean => {
    const edit = buildAcceptanceEdit(draft);
    const ok = runInForm(() => runCommand("acceptance.set", edit), setError);
    if (ok) {
      const latest = useStore.getState().model;
      const latestLs = latest.limit_states ?? [];
      const latestChecks = latest.acceptance?.checks ?? [];
      setDraft((prev) => ({
        limitStates: prev.limitStates.map((r, i) => ({
          ...r,
          origId: r.id,
          orig: latestLs[i] ?? r.orig,
        })),
        checks: prev.checks.map((c, i) => {
          const saved = latestChecks[i] ?? c.orig;
          return {
            ...c,
            orig: saved,
            origLimitText:
              saved && saved.quantity === "story_drift" && saved.limit !== undefined ? inputNumber(saved.limit) : "",
            origGammaText:
              saved && (saved.quantity === "force" || saved.quantity === "capacity") && saved.gamma !== undefined
                ? inputNumber(saved.gamma)
                : "",
            origPhiText:
              saved && (saved.quantity === "force" || saved.quantity === "capacity") && saved.phi !== undefined
                ? inputNumber(saved.phi)
                : "",
          };
        }),
      }));
    }
    return ok;
  };

  return (
    <Dialog
      title={t("acc.title")}
      wide
      buttons={
        <>
          <button onClick={apply}>{t("dlg.apply")}</button>
          <button
            className="primary"
            onClick={() => {
              if (apply()) close();
            }}
          >
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <div className="define-form" style={{ gap: 10 }}>
        <h4>{t("acc.limitStates")}</h4>
        <p className="hint">{t("acc.limitStatesHint")}</p>
        <div data-testid="acc-limit-states" style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          {limitStates.map((row, i) => (
            <div key={row.key} className="row" style={{ gap: 6 }}>
              <input
                type="text"
                aria-label={t("acc.lsId", { n: i + 1 })}
                value={row.id}
                style={{ width: 160 }}
                onChange={(e) => renameLimitState(i, e.target.value)}
              />
              <button
                type="button"
                aria-label={`${t("acc.moveUp")} ${row.id || i + 1}`}
                disabled={i === 0}
                onClick={() => moveLimitState(i, -1)}
              >
                ↑
              </button>
              <button
                type="button"
                aria-label={`${t("acc.moveDown")} ${row.id || i + 1}`}
                disabled={i === limitStates.length - 1}
                onClick={() => moveLimitState(i, 1)}
              >
                ↓
              </button>
              <button
                type="button"
                aria-label={`${t("acc.deleteLs")} ${row.id || i + 1}`}
                onClick={() => deleteLimitState(i)}
              >
                ×
              </button>
            </div>
          ))}
        </div>
        <div className="row">
          <button type="button" onClick={addLimitState}>
            {t("acc.addLimitState")}
          </button>
        </div>

        <h4>{t("acc.checks")}</h4>
        <p className="hint">{t("acc.checksHint")}</p>
        {meanCombos.length === 0 && (
          <EmptyListHint text={t("acc.noMeans")} button={t("acc.openRecordSets")} dialog="recordSets" />
        )}
        <div style={{ overflowX: "auto" }}>
          <table className="grid-table" data-testid="acc-checks" style={{ width: "100%" }}>
            <thead>
              <tr>
                <th>{t("acc.col.id")}</th>
                <th>{t("acc.col.quantity")}</th>
                <th>{t("acc.col.limit")}</th>
                <th>{t("acc.col.atEnd")}</th>
                <th>{t("acc.col.limitState")}</th>
                <th>{t("acc.col.over")}</th>
                <th>{t("acc.col.statistic")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {checks.map((row, i) => {
                const isDrift = row.quantity === "story_drift";
                const isComp = row.quantity === "components";
                const isForce = row.quantity === "force";
                const isCap = row.quantity === "capacity";
                const selectVal = !isComp
                  ? ""
                  : row.lsKey !== null
                    ? `k:${row.lsKey}`
                    : row.limit_state
                      ? `raw:${row.limit_state}`
                      : "";
                const overOptions = [...new Set([...meanCombos, ...(row.over ? [row.over] : [])])];
                return (
                  <Fragment key={row.key}>
                    <tr>
                      <td>
                        <input
                          type="text"
                          aria-label={t("acc.checkId", { n: i + 1 })}
                          value={row.id}
                          style={{ width: 96 }}
                          onChange={(e) => updateCheck(i, { id: e.target.value })}
                        />
                      </td>
                      <td>
                        <select
                          aria-label={t("acc.checkQty", { n: i + 1 })}
                          value={row.quantity}
                          onChange={(e) => updateCheck(i, { quantity: e.target.value as DraftCheck["quantity"] })}
                        >
                          <option value="story_drift">{t("acc.qty.drift")}</option>
                          <option value="components">{t("acc.qty.comp")}</option>
                          <option value="force">{t("acc.qty.force")}</option>
                          <option value="capacity">{t("acc.qty.capacity")}</option>
                        </select>
                      </td>
                      <td>
                        <input
                          type="text"
                          inputMode="decimal"
                          aria-label={t("acc.checkLimit", { n: i + 1 })}
                          value={isDrift ? row.limit : ""}
                          disabled={!isDrift}
                          style={{ width: 72 }}
                          onChange={(e) => updateCheck(i, { limit: e.target.value })}
                        />
                      </td>
                      <td style={{ textAlign: "center" }}>
                        <input
                          type="checkbox"
                          aria-label={t("acc.checkAtEnd", { n: i + 1 })}
                          checked={isDrift && row.atEnd}
                          disabled={!isDrift}
                          onChange={(e) => updateCheck(i, { atEnd: e.target.checked })}
                        />
                      </td>
                      <td>
                        <select
                          aria-label={t("acc.checkLimitState", { n: i + 1 })}
                          value={selectVal}
                          disabled={!isComp}
                          onChange={(e) => {
                            const v = e.target.value;
                            if (v.startsWith("k:")) updateCheck(i, { lsKey: Number(v.slice(2)), limit_state: "" });
                            else if (v.startsWith("raw:")) updateCheck(i, { lsKey: null, limit_state: v.slice(4) });
                            else updateCheck(i, { lsKey: null, limit_state: "" });
                          }}
                        >
                          {!isComp || !selectVal ? <option value="" /> : null}
                          {isComp &&
                            limitStates.map((ls) => (
                              <option key={ls.key} value={`k:${ls.key}`}>
                                {ls.id}
                              </option>
                            ))}
                          {isComp && row.lsKey === null && row.limit_state && (
                            <option value={`raw:${row.limit_state}`}>{row.limit_state}</option>
                          )}
                        </select>
                      </td>
                      <td>
                        <select
                          aria-label={t("acc.checkOver", { n: i + 1 })}
                          value={row.over}
                          onChange={(e) => updateCheck(i, { over: e.target.value })}
                        >
                          {!row.over && <option value="" />}
                          {overOptions.map((c) => (
                            <option key={c} value={c}>
                              {c}
                            </option>
                          ))}
                        </select>
                      </td>
                      <td>
                        <select
                          aria-label={t("acc.checkStat", { n: i + 1 })}
                          value={row.statistic}
                          onChange={(e) => updateCheck(i, { statistic: e.target.value as "mean" | "max" })}
                        >
                          <option value="mean">{t("acc.stat.mean")}</option>
                          <option value="max">{t("acc.stat.max")}</option>
                        </select>
                      </td>
                      <td>
                        <button
                          type="button"
                          aria-label={`${t("acc.deleteCheck")} ${row.id || i + 1}`}
                          onClick={() => deleteCheck(i)}
                        >
                          ×
                        </button>
                      </td>
                    </tr>
                    {isCap && (
                      <tr data-testid={`acc-capacity-detail-${i + 1}`}>
                        <td colSpan={8} style={{ padding: "8px 10px", background: "var(--surface-2, #f7f7f7)" }}>
                          <div className="row" style={{ gap: 10, flexWrap: "wrap", alignItems: "center" }}>
                            <label className="row" style={{ gap: 4 }}>
                              <span>{t("acc.force.gamma")}</span>
                              <input
                                type="text"
                                inputMode="decimal"
                                aria-label={t("acc.checkGamma", { n: i + 1 })}
                                placeholder="1"
                                value={row.gamma}
                                style={{ width: 64 }}
                                onChange={(e) => updateCheck(i, { gamma: e.target.value })}
                              />
                            </label>
                            <label className="row" style={{ gap: 4 }}>
                              <span>{t("acc.force.phi")}</span>
                              <input
                                type="text"
                                inputMode="decimal"
                                aria-label={t("acc.checkPhi", { n: i + 1 })}
                                placeholder="1"
                                value={row.phi}
                                style={{ width: 64 }}
                                onChange={(e) => updateCheck(i, { phi: e.target.value })}
                              />
                            </label>
                            <label className="row" style={{ gap: 4 }}>
                              <span>{t("acc.force.factorOn")}</span>
                              <select
                                aria-label={t("acc.checkFactorOn", { n: i + 1 })}
                                value={row.factorOn}
                                onChange={(e) => updateCheck(i, { factorOn: e.target.value as "" | FactorOn })}
                              >
                                <option value="">{t("acc.force.earthquakeDefault")}</option>
                                <option value="earthquake">{t("acc.force.earthquake")}</option>
                                <option value="total">{t("acc.force.total")}</option>
                              </select>
                            </label>
                          </div>
                        </td>
                      </tr>
                    )}
                    {isForce && (
                      <tr data-testid={`acc-force-detail-${i + 1}`}>
                        <td colSpan={8} style={{ padding: "8px 10px", background: "var(--surface-2, #f7f7f7)" }}>
                          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                            <div className="row" style={{ gap: 10, flexWrap: "wrap", alignItems: "center" }}>
                              <label className="row" style={{ gap: 4 }}>
                                <span>{t("acc.force.component")}</span>
                                <select
                                  aria-label={t("acc.checkForce", { n: i + 1 })}
                                  value={row.force}
                                  onChange={(e) => updateCheck(i, { force: e.target.value })}
                                >
                                  <option value="" />
                                  {FORCE_NAMES.map((fn) => (
                                    <option key={fn} value={fn}>
                                      {fn}
                                    </option>
                                  ))}
                                </select>
                              </label>
                              <label className="row" style={{ gap: 4 }}>
                                <span>{t("acc.force.at")}</span>
                                <select
                                  aria-label={t("acc.checkPierAt", { n: i + 1 })}
                                  value={row.pierAt}
                                  onChange={(e) =>
                                    updateCheck(i, { pierAt: e.target.value as "" | "top" | "bottom" })
                                  }
                                >
                                  <option value="" />
                                  <option value="bottom">{t("acc.force.bottom")}</option>
                                  <option value="top">{t("acc.force.top")}</option>
                                </select>
                              </label>
                              <label className="row" style={{ gap: 4 }}>
                                <span>{t("acc.force.gamma")}</span>
                                <input
                                  type="text"
                                  inputMode="decimal"
                                  aria-label={t("acc.checkGamma", { n: i + 1 })}
                                  placeholder="1"
                                  value={row.gamma}
                                  style={{ width: 64 }}
                                  onChange={(e) => updateCheck(i, { gamma: e.target.value })}
                                />
                              </label>
                              <label className="row" style={{ gap: 4 }}>
                                <span>{t("acc.force.phi")}</span>
                                <input
                                  type="text"
                                  inputMode="decimal"
                                  aria-label={t("acc.checkPhi", { n: i + 1 })}
                                  placeholder="1"
                                  value={row.phi}
                                  style={{ width: 64 }}
                                  onChange={(e) => updateCheck(i, { phi: e.target.value })}
                                />
                              </label>
                              <label className="row" style={{ gap: 4 }}>
                                <span>{t("acc.force.factorOn")}</span>
                                <select
                                  aria-label={t("acc.checkFactorOn", { n: i + 1 })}
                                  value={row.factorOn}
                                  onChange={(e) => updateCheck(i, { factorOn: e.target.value as "" | FactorOn })}
                                >
                                  <option value="">{t("acc.force.earthquakeDefault")}</option>
                                  <option value="earthquake">{t("acc.force.earthquake")}</option>
                                  <option value="total">{t("acc.force.total")}</option>
                                </select>
                              </label>
                            </div>

                            <div>
                              <div className="row" style={{ gap: 8, alignItems: "center", marginBottom: 4 }}>
                                <strong>{t("acc.force.piers")}</strong>
                                <button type="button" onClick={() => addPierRow(i)}>
                                  {t("acc.force.addPier")}
                                </button>
                                <button
                                  type="button"
                                  onClick={() => {
                                    setPasteOpen(pasteOpen === row.key ? null : row.key);
                                    setPasteText("");
                                  }}
                                >
                                  {t("acc.force.pastePiers")}
                                </button>
                              </div>
                              {pasteOpen === row.key && (
                                <div style={{ display: "flex", flexDirection: "column", gap: 4, marginBottom: 6 }}>
                                  <textarea
                                    aria-label={t("acc.force.pasteInput", { n: i + 1 })}
                                    rows={3}
                                    placeholder={t("acc.force.pastePlaceholder")}
                                    value={pasteText}
                                    onChange={(e) => setPasteText(e.target.value)}
                                  />
                                  <div className="row" style={{ gap: 6 }}>
                                    <button type="button" onClick={() => applyPastedPiers(i, pasteText)}>
                                      {t("acc.force.pasteApply")}
                                    </button>
                                    <button type="button" onClick={() => setPasteOpen(null)}>
                                      {t("dlg.cancel")}
                                    </button>
                                  </div>
                                </div>
                              )}
                              {row.piers.length > 0 && (
                                <table
                                  className="grid-table"
                                  data-testid={`acc-force-piers-${i + 1}`}
                                  style={{ width: "100%" }}
                                >
                                  <thead>
                                    <tr>
                                      <th>{t("acc.force.pier")}</th>
                                      <th>{t("acc.force.story")}</th>
                                      <th>{t("acc.force.capacity")}</th>
                                      <th />
                                    </tr>
                                  </thead>
                                  <tbody>
                                    {row.piers.map((pr, pi) => {
                                      const pOpts = [...new Set([...pierIds, ...(pr.pier ? [pr.pier] : [])])];
                                      const sOpts = [...new Set([...storyIds, ...(pr.story ? [pr.story] : [])])];
                                      return (
                                        <tr key={pr.key}>
                                          <td>
                                            <select
                                              aria-label={t("acc.force.pierRowPier", { n: i + 1, r: pi + 1 })}
                                              value={pr.pier}
                                              onChange={(e) => updatePierRow(i, pi, { pier: e.target.value })}
                                            >
                                              {!pr.pier && <option value="" />}
                                              {pOpts.map((p) => (
                                                <option key={p} value={p}>
                                                  {p}
                                                </option>
                                              ))}
                                            </select>
                                          </td>
                                          <td>
                                            <select
                                              aria-label={t("acc.force.pierRowStory", { n: i + 1, r: pi + 1 })}
                                              value={pr.story}
                                              onChange={(e) => updatePierRow(i, pi, { story: e.target.value })}
                                            >
                                              {!pr.story && <option value="" />}
                                              {sOpts.map((s) => (
                                                <option key={s} value={s}>
                                                  {s}
                                                </option>
                                              ))}
                                            </select>
                                          </td>
                                          <td>
                                            <input
                                              type="text"
                                              inputMode="decimal"
                                              aria-label={t("acc.force.pierRowCap", { n: i + 1, r: pi + 1 })}
                                              value={pr.capacityText}
                                              style={{ width: 100 }}
                                              onChange={(e) => updatePierRow(i, pi, { capacityText: e.target.value })}
                                            />
                                          </td>
                                          <td>
                                            <button
                                              type="button"
                                              aria-label={t("acc.force.deletePier", { r: pi + 1 })}
                                              onClick={() => deletePierRow(i, pi)}
                                            >
                                              ×
                                            </button>
                                          </td>
                                        </tr>
                                      );
                                    })}
                                  </tbody>
                                </table>
                              )}
                            </div>

                            <div>
                              <div className="row" style={{ gap: 8, alignItems: "center", marginBottom: 4 }}>
                                <strong>{t("acc.force.targets")}</strong>
                                {linkIds.length > 0 && (
                                  <button type="button" onClick={() => addTargetRow(i, "link")}>
                                    {t("acc.force.addLinkTarget")}
                                  </button>
                                )}
                                {frameIds.length > 0 && (
                                  <button type="button" onClick={() => addTargetRow(i, "frame")}>
                                    {t("acc.force.addFrameTarget")}
                                  </button>
                                )}
                              </div>
                              {row.targets.length > 0 && (
                                <table
                                  className="grid-table"
                                  data-testid={`acc-force-targets-${i + 1}`}
                                  style={{ width: "100%" }}
                                >
                                  <thead>
                                    <tr>
                                      <th>{t("col.kind")}</th>
                                      <th>{t("col.element")}</th>
                                      <th>{t("acc.force.component")}</th>
                                      <th>{t("acc.force.station")}</th>
                                      <th>{t("acc.force.capacity")}</th>
                                      <th />
                                    </tr>
                                  </thead>
                                  <tbody>
                                    {row.targets.map((tg, ti) => {
                                      const elOpts =
                                        tg.kind === "link"
                                          ? [...new Set([...linkIds, ...(tg.element ? [tg.element] : [])])]
                                          : tg.kind === "frame"
                                            ? [...new Set([...frameIds, ...(tg.element ? [tg.element] : [])])]
                                            : [tg.element];
                                      const compOpts = tg.kind === "link" ? LINK_DIRECTIONS : FORCE_NAMES;
                                      return (
                                        <tr key={tg.key}>
                                          <td>{tg.kind}</td>
                                          <td>
                                            <select
                                              aria-label={t("acc.force.targetEl", { n: i + 1, r: ti + 1 })}
                                              value={tg.element}
                                              disabled={tg.kind === "wall"}
                                              onChange={(e) => updateTargetRow(i, ti, { element: e.target.value })}
                                            >
                                              {!tg.element && <option value="" />}
                                              {elOpts.map((el) => (
                                                <option key={el} value={el}>
                                                  {el}
                                                </option>
                                              ))}
                                            </select>
                                          </td>
                                          <td>
                                            <select
                                              aria-label={t("acc.force.targetComp", { n: i + 1, r: ti + 1 })}
                                              value={tg.directionOrForce}
                                              disabled={tg.kind === "wall"}
                                              onChange={(e) =>
                                                updateTargetRow(i, ti, { directionOrForce: e.target.value })
                                              }
                                            >
                                              {compOpts.map((co) => (
                                                <option key={co} value={co}>
                                                  {co}
                                                </option>
                                              ))}
                                            </select>
                                          </td>
                                          <td>
                                            {tg.kind === "frame" ? (
                                              <input
                                                type="text"
                                                inputMode="numeric"
                                                aria-label={t("acc.force.targetStation", { n: i + 1, r: ti + 1 })}
                                                value={tg.stationText}
                                                style={{ width: 56 }}
                                                onChange={(e) =>
                                                  updateTargetRow(i, ti, { stationText: e.target.value })
                                                }
                                              />
                                            ) : (
                                              "—"
                                            )}
                                          </td>
                                          <td>
                                            <input
                                              type="text"
                                              inputMode="decimal"
                                              aria-label={t("acc.force.targetCap", { n: i + 1, r: ti + 1 })}
                                              value={tg.capacityText}
                                              disabled={tg.kind === "wall"}
                                              style={{ width: 100 }}
                                              onChange={(e) =>
                                                updateTargetRow(i, ti, { capacityText: e.target.value })
                                              }
                                            />
                                          </td>
                                          <td>
                                            <button
                                              type="button"
                                              aria-label={t("acc.force.deleteTarget", { r: ti + 1 })}
                                              onClick={() => deleteTargetRow(i, ti)}
                                            >
                                              ×
                                            </button>
                                          </td>
                                        </tr>
                                      );
                                    })}
                                  </tbody>
                                </table>
                              )}
                            </div>
                          </div>
                        </td>
                      </tr>
                    )}
                  </Fragment>
                );
              })}
            </tbody>
          </table>
        </div>
        <div className="row">
          <button type="button" onClick={addCheck}>
            {t("acc.addCheck")}
          </button>
        </div>
        {error && (
          <p className="err" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
