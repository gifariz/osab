// Pure diff from model rows + edited rows to a TableChange ({ set, add, remove }).

import type { EditedRow, RowValues, TableCellValue, TableChange, TableDef, TableRow } from "./types";

function isEmpty(v: TableCellValue): boolean {
  return v === undefined || v === null || v === "";
}

function sameValue(a: TableCellValue, b: TableCellValue): boolean {
  if (isEmpty(a) && isEmpty(b)) return true;
  if (typeof a === "number" && typeof b === "number") {
    if (Number.isNaN(a) && Number.isNaN(b)) return true;
    return a === b;
  }
  return a === b;
}

function hasTouched(touched: EditedRow["touched"], field: string): boolean {
  if (!touched) return true;
  if (touched instanceof Set) return touched.has(field);
  return (touched as readonly string[]).includes(field);
}

/**
 * Compute the minimal TableChange from `modelRows` to `editedRows`.
 * - Each edited row keeps its first `key`, so changing its name field produces a `set` (rename),
 *   never a `remove` + `add`.
 * - Untouched cells (either equal to original or not in `row.touched`) are omitted from `set`.
 * - Rows present in `modelRows` that are missing from `editedRows` or marked `deleted: true`
 *   go into `remove`.
 */
export function diffTable(
  def: Pick<TableDef, "id" | "columns">,
  modelRows: readonly TableRow[],
  editedRows: readonly EditedRow[],
): TableChange {
  const origByKey = new Map<string, TableRow>();
  for (const r of modelRows) origByKey.set(r.key, r);

  const seen = new Set<string>();
  const set: TableChange["set"] = [];
  const add: RowValues[] = [];
  const remove: string[] = [];

  for (const er of editedRows) {
    if (er.deleted) continue;

    if (er.key === null || !origByKey.has(er.key)) {
      const vals: RowValues = {};
      for (const col of def.columns) {
        if (col.readOnly === true) continue;
        if (col.field in er.values && er.values[col.field] !== undefined) {
          vals[col.field] = er.values[col.field];
        }
      }
      add.push(vals);
      continue;
    }

    const orig = origByKey.get(er.key)!;
    seen.add(er.key);

    const changed: RowValues = {};
    let anyChange = false;
    for (const col of def.columns) {
      if (col.readOnly === true) continue;
      if (!hasTouched(er.touched, col.field)) continue;
      if (!(col.field in er.values)) continue;
      const nextVal = er.values[col.field];
      const prevVal = orig.values[col.field];
      if (!sameValue(prevVal, nextVal)) {
        changed[col.field] = nextVal;
        anyChange = true;
      }
    }
    if (anyChange) set.push({ key: er.key, values: changed });
  }

  for (const mr of modelRows) {
    if (!seen.has(mr.key)) remove.push(mr.key);
  }

  return { table: def.id, set, add, remove };
}

export function isEmptyChange(change: TableChange): boolean {
  return change.set.length === 0 && change.add.length === 0 && change.remove.length === 0;
}

/**
 * Keys of the rows `change` sets or removes that are no longer in the model as they were when the editing
 * started (`before`, now `now`): another edit changed or removed them, or moved another row to their place.
 */
export function changedOutside(
  def: Pick<TableDef, "columns">,
  before: readonly TableRow[],
  now: readonly TableRow[],
  change: TableChange,
): string[] {
  if (before === now) return [];
  const was = new Map(before.map((r) => [r.key, r]));
  const is = new Map(now.map((r) => [r.key, r]));
  return [...change.set.map((s) => s.key), ...change.remove].filter((key) => {
    const a = was.get(key);
    const b = is.get(key);
    return !a || !b || def.columns.some((c) => !sameValue(a.values[c.field], b.values[c.field]));
  });
}
