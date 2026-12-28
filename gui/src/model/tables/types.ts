// Core types for editable model tables (no React, pure model data).

import type { Key } from "../messages";
import type { Model } from "../types";
import type { Quantity } from "../../units/units";

export type ColumnKind = "text" | "number" | "words" | "names" | "bool";

export type TableCellValue = string | number | boolean | null | undefined;
export type RowValues = Record<string, TableCellValue>;

export interface TableRow {
  /** Stable key identifying this row in the model before edits. */
  key: string;
  /** Model fields in base units (never display strings or localized labels). */
  values: RowValues;
}

export interface EditedRow {
  /** Original model key, or null for a newly added row. Keeps its first key on rename. */
  key: string | null;
  /** Edited field values in base units. */
  values: RowValues;
  /** When present, only fields in this set are considered for `set` (preserves untouched precision). */
  touched?: ReadonlySet<string> | readonly string[];
  /** When true, marks an existing row for deletion. */
  deleted?: boolean;
}

export interface ColumnDef {
  /** Plain model field name in `RowValues`. */
  field: string;
  /** i18n label key (or plain string for tests). */
  label: Key | (string & {});
  /** Physical quantity for unit conversion, or omitted for unitless / non-numeric columns. */
  quantity?: Quantity;
  kind: ColumnKind;
  required?: boolean;
  /** True if always read-only, or a predicate for row-dependent read-only cells. */
  readOnly?: boolean | ((row: TableRow, model: Model) => boolean);
  /** Allowed choices for `words` or `names` columns. */
  choices?: readonly string[] | ((model: Model, row?: TableRow) => readonly string[]);
}

export interface TableChangeSetItem {
  key: string;
  values: RowValues;
}

export interface TableChange {
  table: string;
  set: TableChangeSetItem[];
  add: RowValues[];
  remove: string[];
}

export interface TableError {
  /** Row key (existing key or `add:<index>` for a new row). */
  key: string;
  /** Column field name, or `""` for a row-level error. */
  field: string;
  /** Localized error message text. */
  message: string;
}

export type TableApplyResult =
  | { ok: true; model: Model }
  | { ok: false; errors: TableError[] };

export interface TableDef {
  id: string;
  columns: readonly ColumnDef[];
  rows(model: Model): TableRow[];
  /** Field holding the row's name when renaming changes the key (e.g. "name"). */
  keyField?: string;
  /** Whether the whole row is read-only (e.g. non-linear-static load cases or decks). */
  rowReadOnly?: (row: TableRow, model: Model) => boolean;
  allowAdd?: boolean;
  allowRemove?: boolean;
  /** Apply a single-table change to a mutable working copy of `model`, pushing any errors. */
  apply?(draft: Model, change: TableChange, errors: TableError[]): void;
}
