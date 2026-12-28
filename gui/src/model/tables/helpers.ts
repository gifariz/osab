// Shared helpers for table definitions: parsing, error mapping, and two-phase rename ordering.

import type { Key, Message } from "../messages";
import { EditError } from "../ops/shared";
import type { RowValues, TableCellValue, TableError } from "./types";

type Translator = (key: Key, params?: Record<string, string | number>) => string;
type MessageFormatter = (m: Message) => string;

let translateFn: Translator = (key, params) =>
  params ? `${key}: ${Object.entries(params).map(([k, v]) => `${k}=${v}`).join(", ")}` : String(key);
let messageTextFn: MessageFormatter = (m) =>
  translateFn(m.key, m.params as Record<string, string | number> | undefined);

/** Registers the UI i18n translator so model/tables stays free of i18n imports. */
export function setTableTranslator(tr: Translator, fmt: MessageFormatter): void {
  translateFn = tr;
  messageTextFn = fmt;
}

export function t(key: Key, params?: Record<string, string | number>): string {
  return translateFn(key, params);
}

export function isEmptyCell(v: TableCellValue): boolean {
  return v === undefined || v === null || (typeof v === "string" && v.trim() === "");
}

export function editErrorText(err: unknown): string {
  if (err instanceof EditError) return messageTextFn({ key: err.key, params: err.params });
  if (err instanceof Error) return err.message;
  return String(err);
}

export function reqText(v: TableCellValue, key: string, field: string, errors: TableError[]): string | null {
  if (isEmptyCell(v)) {
    errors.push({ key, field, message: t("tbl.err.required") });
    return null;
  }
  return String(v).trim();
}

export function optText(v: TableCellValue): string | undefined {
  if (isEmptyCell(v)) return undefined;
  return String(v).trim();
}

export function reqNum(v: TableCellValue, key: string, field: string, errors: TableError[]): number | null {
  if (isEmptyCell(v)) {
    errors.push({ key, field, message: t("tbl.err.required") });
    return null;
  }
  const n = typeof v === "number" ? v : Number(String(v).trim());
  if (!Number.isFinite(n)) {
    errors.push({ key, field, message: t("tbl.err.number") });
    return null;
  }
  return n;
}

/** Returns `undefined` when empty, a finite number when valid, or `null` when invalid (error pushed). */
export function optNum(v: TableCellValue, key: string, field: string, errors: TableError[]): number | undefined | null {
  if (isEmptyCell(v)) return undefined;
  const n = typeof v === "number" ? v : Number(String(v).trim());
  if (!Number.isFinite(n)) {
    errors.push({ key, field, message: t("tbl.err.number") });
    return null;
  }
  return n;
}

export function reqWord<T extends string>(
  v: TableCellValue,
  choices: readonly T[],
  key: string,
  field: string,
  errors: TableError[],
): T | null {
  if (isEmptyCell(v)) {
    errors.push({ key, field, message: t("tbl.err.required") });
    return null;
  }
  const s = String(v).trim();
  if (!choices.includes(s as T)) {
    errors.push({ key, field, message: t("tbl.err.choice", { list: choices.join(", ") }) });
    return null;
  }
  return s as T;
}

export function optWord<T extends string>(
  v: TableCellValue,
  choices: readonly T[],
  key: string,
  field: string,
  errors: TableError[],
): T | undefined | null {
  if (isEmptyCell(v)) return undefined;
  const s = String(v).trim();
  if (!choices.includes(s as T)) {
    errors.push({ key, field, message: t("tbl.err.choice", { list: choices.join(", ") }) });
    return null;
  }
  return s as T;
}

export function mergeRowValues(base: RowValues, patch: RowValues): RowValues {
  return { ...base, ...patch };
}

/**
 * Generates a unique temporary ID that does not collide with any existing or target ID.
 */
export function makeTempId(used: Set<string>, index: number): string {
  let k = index;
  let id = `__tbl_tmp_${k}__`;
  while (used.has(id)) {
    k += 1;
    id = `__tbl_tmp_${k}__`;
  }
  used.add(id);
  return id;
}

/**
 * Resolves a set of renames `{ key, to }` against currently existing IDs, using temporary IDs
 * whenever a target name is currently held by another row (enabling A <-> B swaps and A -> B -> C chains).
 * Returns two sequential rename passes: `phase1` (to temp IDs) and `phase2` (to final IDs).
 */
export function buildRenamePasses(
  existingIds: Iterable<string>,
  renames: readonly { key: string; to: string }[],
): { phase1: { from: string; to: string; origKey: string }[]; phase2: { from: string; to: string; origKey: string }[]; finalKeyOf: Map<string, string> } {
  const used = new Set<string>(existingIds);
  for (const r of renames) used.add(r.to);

  const phase1: { from: string; to: string; origKey: string }[] = [];
  const phase2: { from: string; to: string; origKey: string }[] = [];
  const finalKeyOf = new Map<string, string>();

  const existingSet = new Set<string>(existingIds);
  let seq = 0;
  for (const r of renames) {
    if (r.key === r.to) {
      finalKeyOf.set(r.key, r.to);
      continue;
    }
    // Always stage through a temp ID if target already exists in the model (could be swapped or deleted later).
    if (existingSet.has(r.to)) {
      const tmp = makeTempId(used, seq++);
      phase1.push({ from: r.key, to: tmp, origKey: r.key });
      phase2.push({ from: tmp, to: r.to, origKey: r.key });
    } else {
      phase2.push({ from: r.key, to: r.to, origKey: r.key });
    }
    finalKeyOf.set(r.key, r.to);
  }

  return { phase1, phase2, finalKeyOf };
}
