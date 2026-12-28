// Pure single-table and multi-table apply on one working copy of the model.

import { t } from "./helpers";
import { clone, EditError } from "../ops/shared";
import type { Model } from "../types";
import { getTableDef } from "./registry";
import type { TableApplyResult, TableChange, TableError } from "./types";

/** EditError carrying the full list of cell-level table errors. */
export class TableApplyError extends EditError {
  readonly errors: TableError[];
  constructor(errors: TableError[]) {
    super("tbl.err.apply", { message: errors[0]?.message ?? "" });
    this.errors = errors;
  }
}

/**
 * Dependency order across tables: definitions before objects before assignments/loads/cases.
 * Deletions run in reverse order after all sets/adds so removing an object frees its definition.
 */
export const TABLE_APPLY_ORDER: readonly string[] = [
  "materials",
  "frameSections",
  "areaSections",
  "loadPatterns",
  "pierLabels",
  "spandrelLabels",
  "groups",
  "joints",
  "frames",
  "areas",
  "restraints",
  "springs",
  "frameModifiers",
  "areaModifiers",
  "wallLabelAssignments",
  "groupAssignments",
  "jointLoads",
  "frameLoads",
  "areaLoads",
  "loadCases",
  "loadCombinations",
];

function orderRank(tableId: string): number {
  const i = TABLE_APPLY_ORDER.indexOf(tableId);
  return i >= 0 ? i : TABLE_APPLY_ORDER.length;
}

/**
 * Applies a single-table change to ONE copy of `model`.
 * Collects all errors across set/add/remove; if any error occurs, returns `{ ok: false, errors }`
 * and leaves `model` untouched.
 */
export function applyTableChange(model: Model, change: TableChange): TableApplyResult {
  const def = getTableDef(change.table);
  if (!def || !def.apply) {
    return { ok: false, errors: [{ key: "", field: "", message: t("tbl.err.unknownTable", { id: change.table }) }] };
  }
  const draft = clone(model);
  const errors: TableError[] = [];
  def.apply(draft, change, errors);
  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, model: draft };
}

/**
 * Applies multiple table changes to ONE copy of `model`:
 * 1. Definitions before objects (all `set` and `add` in `TABLE_APPLY_ORDER`).
 * 2. Deletions last, in reverse `TABLE_APPLY_ORDER` (objects/assignments before definitions).
 */
export function applyTableChanges(model: Model, changes: readonly TableChange[]): TableApplyResult {
  if (changes.length === 1) return applyTableChange(model, changes[0]);
  const draft = clone(model);
  const errors: TableError[] = [];

  const sorted = [...changes].sort((a, b) => orderRank(a.table) - orderRank(b.table));

  // Pass 1: set and add in dependency order (definitions -> objects -> assignments/loads).
  for (const ch of sorted) {
    const def = getTableDef(ch.table);
    if (!def || !def.apply) {
      errors.push({ key: "", field: "", message: t("tbl.err.unknownTable", { id: ch.table }) });
      continue;
    }
    if (ch.set.length > 0 || ch.add.length > 0) {
      def.apply(draft, { table: ch.table, set: ch.set, add: ch.add, remove: [] }, errors);
    }
  }

  // Pass 2: deletions last, in reverse dependency order (assignments/objects -> definitions).
  for (let i = sorted.length - 1; i >= 0; i--) {
    const ch = sorted[i];
    if (ch.remove.length === 0) continue;
    const def = getTableDef(ch.table);
    if (!def || !def.apply) continue;
    def.apply(draft, { table: ch.table, set: [], add: [], remove: ch.remove }, errors);
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, model: draft };
}
