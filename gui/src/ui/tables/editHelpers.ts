// Pure display/edit conversion helpers for EditGrid (unit-testable without React).

import { t, tables_, type Key } from "../../i18n";
import type { ColumnDef, EditedRow, RowValues, TableCellValue, TableDef, TableRow } from "../../model/tables/types";
import type { Model } from "../../model/types";
import type { UnitFormat } from "../../units/display";

export interface EditGridRow extends EditedRow {
  /** Stable local row ID (original key for existing rows, or `add:<seq>` for newly added rows). */
  rowId: string;
  /** Original values snapshot when edit mode started (null for added rows). */
  originalValues: RowValues | null;
  /** Set of fields explicitly edited by the user; untouched cells keep full base precision. */
  touched: Set<string>;
}

export function buildEditRows(def: TableDef, model: Model): EditGridRow[] {
  return def.rows(model).map((r) => ({
    rowId: r.key,
    key: r.key,
    values: { ...r.values },
    originalValues: { ...r.values },
    touched: new Set<string>(),
    deleted: false,
  }));
}

export function isCellReadOnly(def: TableDef, col: ColumnDef, row: EditGridRow, model: Model): boolean {
  if (row.deleted) return true;
  if (col.readOnly === true) return true;
  if (row.key === null) return false;
  const tableRow: TableRow = { key: row.key, values: row.values };
  if (def.rowReadOnly && def.rowReadOnly(tableRow, model)) return true;
  if (typeof col.readOnly === "function") return col.readOnly(tableRow, model);
  return false;
}

export function resolveChoices(col: ColumnDef, model: Model, row?: EditGridRow): readonly string[] {
  if (!col.choices) return [];
  if (typeof col.choices === "function") {
    const tr = row && row.key !== null ? { key: row.key, values: row.values } : undefined;
    return col.choices(model, tr);
  }
  return col.choices;
}

export function columnHeader(col: ColumnDef, U: UnitFormat): string {
  const unit = col.quantity ? U.label(col.quantity) : undefined;
  if (col.label in tables_.en) {
    const key = col.label as Key;
    return t(key, unit ? { unit } : undefined);
  }
  if (unit && !col.label.includes(`(${unit})`)) {
    return `${col.label} (${unit})`;
  }
  return col.label;
}

export function formatCellDisplay(val: TableCellValue, col: ColumnDef, U: UnitFormat): string {
  if (val === undefined || val === null || val === "") return "";
  if (col.kind === "bool") return val ? "✓" : "";
  if (col.kind === "number") {
    if (typeof val === "number") {
      if (!Number.isFinite(val)) return "";
      return col.quantity ? U.show(val, col.quantity) : String(val);
    }
    return String(val);
  }
  return String(val);
}

export function parseCellInput(rawText: string, col: ColumnDef, U: UnitFormat): TableCellValue {
  if (col.kind === "bool") {
    const s = rawText.trim().toLowerCase();
    return s === "true" || s === "1" || s === "x" || s === "✓" || s === "yes";
  }
  if (col.kind === "number") {
    const trimmed = rawText.trim();
    if (trimmed === "") return undefined;
    if (col.quantity) {
      const parsed = U.read(trimmed, col.quantity);
      return parsed !== null ? parsed : trimmed;
    }
    const n = Number(trimmed);
    return Number.isFinite(n) ? n : trimmed;
  }
  return rawText.trim();
}

/**
 * Updates a single cell on `rows[rowIndex]` and marks ONLY that field touched.
 * Untouched cells retain their exact original base-unit digits.
 */
export function applyCellEdit(
  rows: readonly EditGridRow[],
  rowIndex: number,
  col: ColumnDef,
  rawText: string,
  U: UnitFormat,
): EditGridRow[] {
  const cur = rows[rowIndex];
  if (!cur) return [...rows];
  const prevShown = formatCellDisplay(cur.values[col.field], col, U);
  // If the displayed text did not change, do not touch the cell (preserves exact base digits).
  if (rawText === prevShown) return [...rows];
  const parsed = parseCellInput(rawText, col, U);
  const nextTouched = new Set(cur.touched);
  nextTouched.add(col.field);
  const nextRow: EditGridRow = {
    ...cur,
    values: { ...cur.values, [col.field]: parsed },
    touched: nextTouched,
  };
  return rows.map((r, i) => (i === rowIndex ? nextRow : r));
}

export function addBlankRow(def: TableDef, rows: readonly EditGridRow[], seq: number): EditGridRow[] {
  const values: RowValues = {};
  for (const col of def.columns) {
    if (col.readOnly === true) continue;
    if (col.kind === "bool") values[col.field] = false;
    else if (col.kind === "words" && Array.isArray(col.choices) && col.choices.length > 0) values[col.field] = col.choices[0];
    else values[col.field] = "";
  }
  return [
    ...rows,
    {
      rowId: `add:${seq}`,
      key: null,
      values,
      originalValues: null,
      touched: new Set<string>(),
      deleted: false,
    },
  ];
}

export function toggleDeleteRows(rows: readonly EditGridRow[], selectedIds: ReadonlySet<string>): EditGridRow[] {
  if (selectedIds.size === 0) return [...rows];
  // If any selected existing row is not yet deleted, mark all selected existing rows deleted; otherwise restore them.
  const anyAliveExisting = rows.some((r) => selectedIds.has(r.rowId) && r.key !== null && !r.deleted);
  const out: EditGridRow[] = [];
  for (const r of rows) {
    if (!selectedIds.has(r.rowId)) {
      out.push(r);
      continue;
    }
    if (r.key === null) {
      // Drop newly added row directly.
      continue;
    }
    out.push({ ...r, deleted: anyAliveExisting });
  }
  return out;
}

export function fillDownColumn(
  def: TableDef,
  rows: readonly EditGridRow[],
  selectedIds: ReadonlySet<string>,
  field: string,
  model: Model,
): EditGridRow[] {
  const col = def.columns.find((c) => c.field === field);
  if (!col || selectedIds.size < 2) return [...rows];
  const firstIdx = rows.findIndex((r) => selectedIds.has(r.rowId) && !r.deleted);
  if (firstIdx < 0) return [...rows];
  const srcVal = rows[firstIdx].values[field];
  return rows.map((r, idx) => {
    if (idx === firstIdx || !selectedIds.has(r.rowId) || r.deleted) return r;
    if (isCellReadOnly(def, col, r, model)) return r;
    const nextTouched = new Set(r.touched);
    nextTouched.add(field);
    return {
      ...r,
      values: { ...r.values, [field]: srcVal },
      touched: nextTouched,
    };
  });
}

/** Maps `add:<index>` error keys back to the `rowId` of the corresponding added row. */
export function resolveErrorRowId(rows: readonly EditGridRow[], errorKey: string): string {
  if (!errorKey.startsWith("add:")) return errorKey;
  const idx = Number(errorKey.slice(4));
  const added = rows.filter((r) => !r.deleted && r.key === null);
  return added[idx]?.rowId ?? errorKey;
}
