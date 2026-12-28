// Pure TSV clipboard parser for editable model tables (STEP 13).
// - Splits tab-separated lines (handling CRLF/LF and RFC-4180 quoted cells).
// - Skips a leading heading row matching the columns in English or Indonesian.
// - Parses numbers with decimal point or decimal comma; refuses ambiguous
//   "1.234" / "1,234" tokens when the rest of the block does not decide the style.

import { tables_, t, type Key } from "../../i18n";
import type { ColumnDef, RowValues, TableCellValue, TableDef, TableError } from "../../model/tables/types";
import type { Model } from "../../model/types";
import type { UnitFormat } from "../../units/display";
import { columnHeader, formatCellDisplay, isCellReadOnly, type EditGridRow } from "./editHelpers";

export type NumberStyle = "dot" | "comma" | "unknown" | "mixed";

export interface PasteCellError {
  /** 0-based row offset within the data rows (after any skipped header line). */
  rowOffset: number;
  /** 0-based column offset within the pasted block. */
  colOffset: number;
  field: string;
  message: string;
}

export interface ParsedPaste {
  skippedHeader: boolean;
  /** Parsed cell values in base units (ready to store on EditGridRow.values). */
  rows: TableCellValue[][];
  errors: PasteCellError[];
  style: NumberStyle;
}

/** Splits TSV clipboard text into a 2D array of raw cell strings. */
export function parseTsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let inQuotes = false;
  let i = 0;
  const n = text.length;

  while (i < n) {
    const ch = text[i];
    if (inQuotes) {
      if (ch === '"') {
        if (i + 1 < n && text[i + 1] === '"') {
          cell += '"';
          i += 2;
        } else {
          inQuotes = false;
          i++;
        }
      } else {
        cell += ch;
        i++;
      }
      continue;
    }

    if (ch === '"' && cell.length === 0) {
      inQuotes = true;
      i++;
    } else if (ch === "\t") {
      row.push(cell);
      cell = "";
      i++;
    } else if (ch === "\r" || ch === "\n") {
      row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
      if (ch === "\r" && i + 1 < n && text[i + 1] === "\n") i += 2;
      else i++;
    } else {
      cell += ch;
      i++;
    }
  }
  if (cell.length > 0 || row.length > 0) {
    row.push(cell);
    rows.push(row);
  }
  // Drop trailing completely empty lines (spreadsheets append a trailing newline).
  while (rows.length > 0 && rows[rows.length - 1].every((c) => c === "")) {
    rows.pop();
  }
  return rows;
}

function normHead(s: string): string {
  return s.trim().toLowerCase().replace(/\s+/g, " ");
}

function stripUnitSuffix(s: string): string {
  return s.replace(/\s*\([^)]*\)\s*$/, "").trim();
}

/** All acceptable header strings (EN & ID, with or without unit suffix, plus raw field) for a column. */
export function columnHeaderCandidates(col: ColumnDef, U: UnitFormat): Set<string> {
  const out = new Set<string>();
  const unit = col.quantity ? U.label(col.quantity) : undefined;
  out.add(normHead(col.field));
  out.add(normHead(col.label));
  if (unit) out.add(normHead(`${col.label} (${unit})`));

  if (col.label in tables_.en) {
    const key = col.label as Key;
    for (const lang of ["en", "id"] as const) {
      const raw = tables_[lang][key] ?? tables_.en[key];
      const filled = unit ? raw.replace(/\{unit\}/g, unit) : raw;
      out.add(normHead(filled));
      out.add(normHead(stripUnitSuffix(filled)));
    }
  }
  return out;
}

/** True when `firstRow` repeats the headings of `cols` in English or Indonesian. */
export function isHeaderRow(firstRow: readonly string[], cols: readonly ColumnDef[], U: UnitFormat): boolean {
  if (firstRow.length === 0 || cols.length === 0) return false;
  const count = Math.min(firstRow.length, cols.length);
  let matched = 0;
  for (let c = 0; c < count; c++) {
    const raw = normHead(firstRow[c]);
    if (!raw) continue;
    const cands = columnHeaderCandidates(cols[c], U);
    if (!cands.has(raw) && !cands.has(normHead(stripUnitSuffix(raw)))) {
      return false;
    }
    matched++;
  }
  return matched > 0;
}

// Single-separator token of the form ±1.234 or ±1,234 (1-3 leading non-zero digits, 1 separator, 3 trailing digits).
const AMBIGUOUS_RE = /^[+-]?[1-9]\d{0,2}([.,])\d{3}$/;
const BOTH_DOT_DEC_RE = /^[+-]?\d{1,3}(?:,\d{3})+\.\d+(?:[eE][+-]?\d+)?$/;
const BOTH_COMMA_DEC_RE = /^[+-]?\d{1,3}(?:\.\d{3})+,\d+(?:[eE][+-]?\d+)?$/;
const MULTI_COMMA_THOU_RE = /^[+-]?\d{1,3}(?:,\d{3}){2,}$/;
const MULTI_DOT_THOU_RE = /^[+-]?\d{1,3}(?:\.\d{3}){2,}$/;
const SINGLE_DOT_RE = /^[+-]?(\d*)\.(\d+)(?:[eE][+-]?\d+)?$/;
const SINGLE_COMMA_RE = /^[+-]?(\d*),(\d+)(?:[eE][+-]?\d+)?$/;

/** Classifies a single numeric token's decimal-separator evidence, or null if neutral/ambiguous/non-numeric. */
function tokenEvidence(raw: string): "dot" | "comma" | null {
  const s = raw.trim();
  if (!s) return null;
  if (BOTH_DOT_DEC_RE.test(s) || MULTI_COMMA_THOU_RE.test(s)) return "dot";
  if (BOTH_COMMA_DEC_RE.test(s) || MULTI_DOT_THOU_RE.test(s)) return "comma";
  if (AMBIGUOUS_RE.test(s)) return null;

  const dm = SINGLE_DOT_RE.exec(s);
  if (dm) {
    // e.g. "0.123", ".5", "1.5", "1.2345", "1000.123", "1.234e-3" -> unambiguously dot-decimal
    return "dot";
  }
  const cm = SINGLE_COMMA_RE.exec(s);
  if (cm) {
    // e.g. "0,123", ",5", "1,5", "1,2345", "1000,123", "1,234e-3" -> unambiguously comma-decimal
    return "comma";
  }
  return null;
}

/** Detects whether a block of numeric strings uses dot-decimal, comma-decimal, mixed, or unknown. */
export function detectBlockNumberStyle(tokens: readonly string[]): NumberStyle {
  let sawDot = false;
  let sawComma = false;
  for (const tok of tokens) {
    const ev = tokenEvidence(tok);
    if (ev === "dot") sawDot = true;
    else if (ev === "comma") sawComma = true;
    if (sawDot && sawComma) return "mixed";
  }
  if (sawDot) return "dot";
  if (sawComma) return "comma";
  return "unknown";
}

export type NumberParseResult =
  | { ok: true; value: number | undefined }
  | { ok: false; ambiguous: boolean; message: string };

/**
 * Parses one numeric string given the block's detected `style`.
 * Refuses ambiguous "1.234" / "1,234" when `style` is `"unknown"` or `"mixed"`.
 */
export function parsePastedNumber(raw: string, style: NumberStyle): NumberParseResult {
  const s = raw.trim();
  if (s === "") return { ok: true, value: undefined };

  // Check ambiguous single-separator 3-digit token first.
  if (AMBIGUOUS_RE.test(s)) {
    if (style === "unknown" || style === "mixed") {
      return { ok: false, ambiguous: true, message: t("tbl.err.ambiguousNumber", { raw: s }) };
    }
    const sep = s.includes(",") ? "," : ".";
    const normalized =
      style === "dot"
        ? sep === ","
          ? s.replace(/,/g, "")
          : s
        : sep === "."
          ? s.replace(/\./g, "")
          : s.replace(",", ".");
    const n = Number(normalized);
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }

  // Both separators present
  if (BOTH_DOT_DEC_RE.test(s)) {
    const n = Number(s.replace(/,/g, ""));
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }
  if (BOTH_COMMA_DEC_RE.test(s)) {
    const n = Number(s.replace(/\./g, "").replace(",", "."));
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }
  // Multiple thousands separators without decimals
  if (MULTI_COMMA_THOU_RE.test(s)) {
    const n = Number(s.replace(/,/g, ""));
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }
  if (MULTI_DOT_THOU_RE.test(s)) {
    const n = Number(s.replace(/\./g, ""));
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }
  // Single comma decimal (unambiguous, e.g. "1,5", "0,123", "1,23e-4")
  if (SINGLE_COMMA_RE.test(s)) {
    const n = Number(s.replace(",", "."));
    return Number.isFinite(n) ? { ok: true, value: n } : { ok: false, ambiguous: false, message: t("tbl.err.number") };
  }
  // Standard JS number (integers, unambiguous dot decimals, scientific notation)
  const n = Number(s);
  if (Number.isFinite(n)) return { ok: true, value: n };
  return { ok: false, ambiguous: false, message: t("tbl.err.number") };
}

/**
 * Parses clipboard TSV text into typed cell values for `cols` (starting at the paste anchor column).
 * Converts numeric values from display units `U` into base model units.
 */
export function parsePasteBlock(text: string, cols: readonly ColumnDef[], U: UnitFormat): ParsedPaste {
  const rawRows = parseTsv(text);
  if (rawRows.length === 0) {
    return { skippedHeader: false, rows: [], errors: [], style: "unknown" };
  }
  const skippedHeader = isHeaderRow(rawRows[0], cols, U);
  const dataRows = skippedHeader ? rawRows.slice(1) : rawRows;

  // Collect all numeric-column tokens across the block to infer decimal style.
  const numericTokens: string[] = [];
  for (const r of dataRows) {
    const limit = Math.min(r.length, cols.length);
    for (let c = 0; c < limit; c++) {
      if (cols[c].kind === "number") numericTokens.push(r[c]);
    }
  }
  const style = detectBlockNumberStyle(numericTokens);

  const outRows: TableCellValue[][] = [];
  const errors: PasteCellError[] = [];

  for (let rIdx = 0; rIdx < dataRows.length; rIdx++) {
    const rawRow = dataRows[rIdx];
    const limit = Math.min(rawRow.length, cols.length);
    const outRow: TableCellValue[] = [];
    for (let c = 0; c < limit; c++) {
      const col = cols[c];
      const raw = rawRow[c];
      if (col.kind === "bool") {
        const low = raw.trim().toLowerCase();
        outRow.push(low === "true" || low === "1" || low === "x" || low === "✓" || low === "yes" || low === "ya");
      } else if (col.kind === "number") {
        const res = parsePastedNumber(raw, style);
        if (!res.ok) {
          errors.push({ rowOffset: rIdx, colOffset: c, field: col.field, message: res.message });
          outRow.push(raw.trim());
        } else if (res.value === undefined) {
          outRow.push(undefined);
        } else {
          outRow.push(col.quantity ? (U.read(String(res.value), col.quantity) ?? res.value) : res.value);
        }
      } else {
        outRow.push(raw.trim());
      }
    }
    outRows.push(outRow);
  }

  return { skippedHeader, rows: outRows, errors, style };
}

/** Formats selected rows (with headings) or the active cell as TSV for clipboard copy. */
export function formatCopyTsv(
  def: TableDef,
  rows: readonly EditGridRow[],
  viewIndices: readonly number[],
  selectedRowIds: ReadonlySet<string>,
  activePos: { viewIdx: number; colIdx: number } | null,
  U: UnitFormat,
): string {
  const cols = def.columns;
  if (selectedRowIds.size > 0) {
    const header = cols.map((c) => columnHeader(c, U)).join("\t");
    const lines = [header];
    for (const rIdx of viewIndices) {
      const r = rows[rIdx];
      if (!r || !selectedRowIds.has(r.rowId)) continue;
      lines.push(cols.map((c) => formatCellDisplay(r.values[c.field], c, U)).join("\t"));
    }
    return lines.join("\n");
  }
  if (activePos) {
    const rIdx = viewIndices[activePos.viewIdx];
    const r = rIdx !== undefined ? rows[rIdx] : undefined;
    const col = cols[activePos.colIdx];
    if (r && col) return formatCellDisplay(r.values[col.field], col, U);
  }
  return "";
}

export type PasteApplyResult =
  | { ok: true; rows: EditGridRow[]; nextSeq: number; cellsPasted: number }
  | { ok: false; errors: TableError[] };

function makeAddedRow(def: TableDef, seq: number): EditGridRow {
  const values: RowValues = {};
  for (const col of def.columns) {
    if (col.readOnly === true) continue;
    if (col.kind === "bool") values[col.field] = false;
    else if (col.kind === "words" && Array.isArray(col.choices) && col.choices.length > 0) values[col.field] = col.choices[0];
    else values[col.field] = "";
  }
  return {
    rowId: `add:${seq}`,
    key: null,
    values,
    originalValues: null,
    touched: new Set<string>(),
    deleted: false,
  };
}

/**
 * Applies a TSV paste starting at `(startViewIdx, startColIdx)` in `viewIndices`.
 * Rows past the end of `viewIndices` become new rows; any read-only cell or parse error refuses the paste.
 */
export function applyPasteBlock(
  def: TableDef,
  rows: readonly EditGridRow[],
  model: Model,
  U: UnitFormat,
  text: string,
  startViewIdx: number,
  startColIdx: number,
  viewIndices: readonly number[],
  startAddSeq: number,
): PasteApplyResult {
  const targetCols = def.columns.slice(startColIdx);
  const parsed = parsePasteBlock(text, targetCols, U);
  if (parsed.rows.length === 0) {
    return { ok: true, rows: [...rows], nextSeq: startAddSeq, cellsPasted: 0 };
  }

  // First pass: verify no read-only cells and collect any parse errors.
  const errors: TableError[] = [];
  const nextRows: EditGridRow[] = rows.map((r) => ({
    ...r,
    values: { ...r.values },
    touched: new Set(r.touched),
  }));
  let seq = startAddSeq;
  const targetRowIndices: number[] = [];

  for (let rOff = 0; rOff < parsed.rows.length; rOff++) {
    const vPos = startViewIdx + rOff;
    if (vPos < viewIndices.length) {
      targetRowIndices.push(viewIndices[vPos]);
    } else {
      if (def.allowAdd === false) {
        errors.push({
          key: "",
          field: targetCols[0]?.field ?? "",
          message: t("tbl.err.readOnlyCell"),
        });
        return { ok: false, errors };
      }
      const added = makeAddedRow(def, seq++);
      nextRows.push(added);
      targetRowIndices.push(nextRows.length - 1);
    }
  }

  // Check read-only cells across the whole block before accepting.
  for (let rOff = 0; rOff < parsed.rows.length; rOff++) {
    const targetRow = nextRows[targetRowIndices[rOff]];
    const pastedRow = parsed.rows[rOff];
    for (let cOff = 0; cOff < pastedRow.length; cOff++) {
      const col = targetCols[cOff];
      if (!col) continue;
      if (isCellReadOnly(def, col, targetRow, model)) {
        errors.push({
          key: targetRow.rowId,
          field: col.field,
          message: t("tbl.err.pasteReadOnly", { row: startViewIdx + rOff + 1, col: columnHeader(col, U) }),
        });
      }
    }
  }
  if (errors.length > 0) return { ok: false, errors };

  // Report any numeric parse / ambiguity errors at their exact target cells.
  if (parsed.errors.length > 0) {
    for (const pe of parsed.errors) {
      const targetRow = nextRows[targetRowIndices[pe.rowOffset]];
      errors.push({
        key: targetRow?.rowId ?? "",
        field: pe.field,
        message: pe.message,
      });
    }
    return { ok: false, errors };
  }

  // Write values and mark touched.
  let cellsPasted = 0;
  for (let rOff = 0; rOff < parsed.rows.length; rOff++) {
    const targetRow = nextRows[targetRowIndices[rOff]];
    const pastedRow = parsed.rows[rOff];
    for (let cOff = 0; cOff < pastedRow.length; cOff++) {
      const col = targetCols[cOff];
      if (!col) continue;
      cellsPasted++;
      // A text the cell shows already is no edit, as in typing: the cell keeps its full digits.
      if (formatCellDisplay(targetRow.values[col.field], col, U) === formatCellDisplay(pastedRow[cOff], col, U)) continue;
      targetRow.values[col.field] = pastedRow[cOff];
      targetRow.touched.add(col.field);
    }
  }

  return { ok: true, rows: nextRows, nextSeq: seq, cellsPasted };
}
