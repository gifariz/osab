// Maps parsed .xlsx sheets to editable TableChange diffs (STEP 24 & STEP 25).
// Supports EN and ID sheet/column names, arbitrary column order, unit conversion from the units row,
// preserving missing columns, and "leave" vs "delete" handling for rows absent from the file.

import { getLang, t, tables_, type Key, type Lang } from "../../i18n";
import { diffTable } from "../../model/tables/diff";
import { allTableDefs } from "../../model/tables/registry";
import type { ColumnDef, EditedRow, RowValues, TableCellValue, TableChange, TableDef, TableRow } from "../../model/tables/types";
import type { Model } from "../../model/types";
import type { UnitFormat } from "../../units/display";
import { UNIT_SYSTEMS, unitOf, type Quantity, type Unit, type UnitSystem } from "../../units/units";
import { sheetNames, type Cell, type Sheet } from "./xlsx";
import { TABLE_LABEL, type TableId } from "./tableData";
import type { ReadSheet } from "./xlsxRead";

export type MissingRowsMode = "leave" | "delete";

/** Maximum .xlsx file size accepted by Import from Excel before parsing (10 MB). */
export const MAX_IMPORT_BYTES = 10 * 1024 * 1024;

export interface SheetImportSummary {
  sheetName: string;
  tableId: string | null;
  changed: number;
  added: number;
  deleted: number;
  unchanged: number;
  errors: string[];
  change: TableChange | null;
}

export interface WorkbookImportPlan {
  sheets: SheetImportSummary[];
  changes: TableChange[];
  hasErrors: boolean;
}

// ── Unit lookup table ───────────────────────────────────────────────────────────────────────────

const m = 1, mm = 0.001, cm = 0.01, ft = 0.3048, inch = 0.0254;
const kN = 1, N = 0.001, kgf = 9.80665e-3, tonf = 9.80665, lb = 4.4482216152605e-3, kip = 4.4482216152605;

/** Extra commonly used units per quantity beyond the three built-in display systems (SI, MKS, US). */
const EXTRA_UNITS: Partial<Record<Quantity, Record<string, { factor: number; offset?: number }>>> = {
  distance: { mm: { factor: mm }, cm: { factor: cm }, m: { factor: m }, in: { factor: inch }, ft: { factor: ft } },
  sectionLength: { mm: { factor: mm }, cm: { factor: cm }, m: { factor: m }, in: { factor: inch }, ft: { factor: ft } },
  sectionArea: { "mm²": { factor: mm ** 2 }, mm2: { factor: mm ** 2 }, "cm²": { factor: cm ** 2 }, cm2: { factor: cm ** 2 }, "m²": { factor: m ** 2 }, m2: { factor: m ** 2 }, "in²": { factor: inch ** 2 }, in2: { factor: inch ** 2 }, "ft²": { factor: ft ** 2 }, ft2: { factor: ft ** 2 } },
  length4: { "mm⁴": { factor: mm ** 4 }, mm4: { factor: mm ** 4 }, "cm⁴": { factor: cm ** 4 }, cm4: { factor: cm ** 4 }, "m⁴": { factor: m ** 4 }, m4: { factor: m ** 4 }, "in⁴": { factor: inch ** 4 }, in4: { factor: inch ** 4 }, "ft⁴": { factor: ft ** 4 }, ft4: { factor: ft ** 4 } },
  angle: { "°": { factor: 1 }, deg: { factor: 1 }, rad: { factor: 180 / Math.PI } },
  force: { N: { factor: N }, kN: { factor: kN }, kgf: { factor: kgf }, tonf: { factor: tonf }, lb: { factor: lb }, kip: { factor: kip } },
  moment: { "N·m": { factor: N * m }, "kN·m": { factor: kN * m }, "kN-m": { factor: kN * m }, "tonf·m": { factor: tonf * m }, "kip·ft": { factor: kip * ft }, "kip·in": { factor: kip * inch } },
  forcePerLength: { "N/m": { factor: N / m }, "kN/m": { factor: kN / m }, "tonf/m": { factor: tonf / m }, "kip/ft": { factor: kip / ft }, "kip/in": { factor: kip / inch } },
  forcePerArea: { Pa: { factor: 1e-3 }, kPa: { factor: 1 }, MPa: { factor: 1000 }, "kN/m²": { factor: kN / m ** 2 }, "kN/m2": { factor: kN / m ** 2 }, "kgf/m²": { factor: kgf / m ** 2 }, "lb/ft²": { factor: lb / ft ** 2 }, psf: { factor: lb / ft ** 2 } },
  stress: { Pa: { factor: 1e-3 }, kPa: { factor: 1 }, MPa: { factor: 1000 }, GPa: { factor: 1e6 }, psi: { factor: lb / inch ** 2 }, ksi: { factor: kip / inch ** 2 }, "lb/in²": { factor: lb / inch ** 2 }, "kgf/mm²": { factor: kgf / mm ** 2 }, "kgf/cm²": { factor: kgf / cm ** 2 } },
  modulus: { Pa: { factor: 1e-3 }, kPa: { factor: 1 }, MPa: { factor: 1000 }, GPa: { factor: 1e6 }, psi: { factor: lb / inch ** 2 }, ksi: { factor: kip / inch ** 2 }, "lb/in²": { factor: lb / inch ** 2 }, "kgf/mm²": { factor: kgf / mm ** 2 }, "kgf/cm²": { factor: kgf / cm ** 2 } },
  weightPerVolume: { "kN/m³": { factor: kN / m ** 3 }, "kN/m3": { factor: kN / m ** 3 }, "kgf/m³": { factor: kgf / m ** 3 }, "lb/ft³": { factor: lb / ft ** 3 }, pcf: { factor: lb / ft ** 3 } },
  massPerVolume: { "kg/m³": { factor: 0.001 }, "kg/m3": { factor: 0.001 }, "t/m³": { factor: 1 }, "t/m3": { factor: 1 } },
  transStiffness: { "kN/m": { factor: kN / m }, "kN/mm": { factor: kN / mm }, "tonf/m": { factor: tonf / m }, "tonf/mm": { factor: tonf / mm }, "kip/in": { factor: kip / inch }, "kip/ft": { factor: kip / ft } },
  rotStiffness: { "kN·m/rad": { factor: kN * m }, "tonf·mm/rad": { factor: tonf * mm }, "kip·in/rad": { factor: kip * inch }, "kip·ft/rad": { factor: kip * ft } },
};

function normUnit(s: string): string {
  return s.trim().replace(/\s+/g, "");
}

export function resolveUnit(quantity: Quantity, rawLabel: string): { factor: number; offset?: number } | null {
  const target = normUnit(rawLabel);
  if (!target) return null;
  for (const sys of UNIT_SYSTEMS) {
    const u: Unit = unitOf(quantity, sys);
    if (normUnit(u.label) === target) return { factor: u.factor, offset: u.offset };
  }
  const extra = EXTRA_UNITS[quantity];
  if (extra) {
    for (const [k, v] of Object.entries(extra)) {
      if (normUnit(k) === target) return v;
    }
  }
  return null;
}

// ── Sheet & column name matching (EN & ID) ──────────────────────────────────────────────────────

const oneSpaced = (s: string) => s.trim().replace(/\s+/g, " ");

function normName(s: string): string {
  return oneSpaced(s).toLowerCase();
}

function stripParenUnit(s: string): { base: string; unit: string | null } {
  const mParen = /^(.*?)\s*\(([^()]*)\)\s*$/.exec(s.trim());
  if (!mParen) return { base: s.trim(), unit: null };
  return { base: mParen[1].trim(), unit: mParen[2].trim() || null };
}

function matchTableDef(sheetName: string, titleRowText: string | null): TableDef | null {
  const candidates: string[] = [];
  if (titleRowText) {
    const stripped = titleRowText.replace(/^table\s*:\s*/i, "").trim();
    if (stripped) candidates.push(normName(stripped));
  }
  candidates.push(normName(sheetName));

  const defs = allTableDefs();
  for (const cand of candidates) {
    for (const def of defs) {
      if (normName(def.id) === cand) return def;
      const labelKey = TABLE_LABEL[def.id as TableId];
      if (!labelKey) continue;
      const enTitle = tables_.en[labelKey] ?? "";
      const idTitle = tables_.id[labelKey] ?? "";
      const enShort = sheetNames([enTitle])[0];
      const idShort = sheetNames([idTitle])[0];
      if (
        normName(enTitle) === cand ||
        normName(idTitle) === cand ||
        normName(enShort) === cand ||
        normName(idShort) === cand
      ) {
        return def;
      }
    }
  }
  return null;
}

/** A column's heading without its unit. */
function heading(col: ColumnDef, lang: Lang): string {
  const label = col.label in tables_.en ? tables_[lang][col.label as Key] : col.label;
  return label.replace(/\s*\(\{unit\}\)/g, "").replace(/\{unit\}/g, "").trim();
}

/** The names a column goes by: its field and its label in both languages, with and without a unit. */
export function columnNames(col: ColumnDef): Set<string> {
  const out = new Set<string>();
  out.add(oneSpaced(col.field));
  const addLabel = (raw: string) => {
    const clean = raw.replace(/\s*\(\{unit\}\)/g, "").replace(/\{unit\}/g, "").trim();
    if (clean) out.add(oneSpaced(clean));
    const { base } = stripParenUnit(clean);
    if (base) out.add(oneSpaced(base));
  };
  if (col.label in tables_.en) {
    addLabel(tables_.en[col.label as Key]);
    addLabel(tables_.id[col.label as Key]);
  } else {
    addLabel(col.label);
  }
  return out;
}

export interface MatchedColumn {
  sheetCol: number;
  col: ColumnDef;
  headerText: string;
  inlineUnit: string | null;
}

/**
 * The table's columns a sheet's header row names, each once. A heading written as a column's own name is that column.
 * Upper and lower case are ignored for the other headings, among the columns left; one that then fits several columns is `unclear`.
 */
export function matchColumns(def: TableDef, headerRow: readonly Cell[]): { matched: MatchedColumn[]; unclear: { headerText: string; cols: ColumnDef[] }[] } {
  const names = def.columns.map((col) => {
    const exact = columnNames(col);
    return { col, exact, anyCase: new Set([...exact].map(normName)) };
  });
  const heads = headerRow
    .map((cell, sheetCol) => ({ sheetCol, headerText: String(cell ?? "").trim() }))
    .filter((h) => h.headerText !== "")
    .map((h) => {
      const { base, unit } = stripParenUnit(h.headerText);
      const own = names.filter((n) => n.exact.has(oneSpaced(h.headerText)) || n.exact.has(oneSpaced(base))).map((n) => n.col);
      const anyCase = names.filter((n) => n.anyCase.has(normName(h.headerText)) || n.anyCase.has(normName(base))).map((n) => n.col);
      return { ...h, inlineUnit: unit, own, anyCase };
    });
  const matched: MatchedColumn[] = [];
  const unclear: { headerText: string; cols: ColumnDef[] }[] = [];
  const used = new Set<ColumnDef>();
  for (const exact of [true, false]) {
    for (const h of heads) {
      if (exact !== h.own.length > 0) continue;
      const cols = (exact ? h.own : h.anyCase).filter((c) => !used.has(c));
      if (cols.length > 1) unclear.push({ headerText: h.headerText, cols });
      if (cols.length !== 1) continue;
      used.add(cols[0]);
      matched.push({ sheetCol: h.sheetCol, col: cols[0], headerText: h.headerText, inlineUnit: h.inlineUnit });
    }
  }
  return { matched: matched.sort((a, b) => a.sheetCol - b.sheetCol), unclear };
}

// ── Exporting an editable table at full precision ───────────────────────────────────────────────

/**
 * Build a worksheet for an editable `TableDef` with full-precision numeric values in `U`'s display units,
 * matching the standard 3-row header (`TABLE: <title>`, column names, units row).
 */
export function exportEditableSheet(def: TableDef, title: string, model: Model, U: UnitFormat): Sheet {
  const headers: Cell[] = [];
  const unitsRow: Cell[] = [];
  for (const col of def.columns) {
    headers.push(heading(col, "en"));
    unitsRow.push(col.quantity ? U.label(col.quantity) : "");
  }
  const dataRows: Cell[][] = def.rows(model).map((r) =>
    def.columns.map((col) => {
      const v = r.values[col.field];
      if (v === undefined || v === null || v === "") return "";
      if (col.kind === "bool") return v ? "TRUE" : "FALSE";
      if (col.kind === "number" && typeof v === "number") {
        if (!Number.isFinite(v)) return "";
        return col.quantity ? U.value(v, col.quantity) : v;
      }
      return String(v);
    }),
  );
  return {
    name: title,
    boldRows: 3,
    rows: [[`TABLE: ${title}`], headers, unitsRow, ...dataRows],
  };
}

// ── Row key matching ────────────────────────────────────────────────────────────────────────────

function naturalRowKey(def: TableDef, values: RowValues): string | null {
  if (def.keyField) {
    const v = values[def.keyField];
    return v !== undefined && v !== null && String(v).trim() !== "" ? String(v).trim() : null;
  }
  if (def.id === "restraints" || def.id === "springs") {
    const n = values.node;
    return n !== undefined && n !== null && String(n).trim() !== "" ? String(n).trim() : null;
  }
  if (def.id === "frameModifiers" || def.id === "areaModifiers" || def.id === "wallLabelAssignments") {
    const k = values.kind;
    const o = values.object;
    if (k && o) return `${String(k).trim()}\x00${String(o).trim()}`;
    return null;
  }
  if (def.id === "groupAssignments") {
    const g = values.group;
    const k = values.kind;
    const o = values.object;
    if (g && k && o) return `${String(g).trim()}\x00${String(k).trim()}\x00${String(o).trim()}`;
    return null;
  }
  return null;
}

function isRowEmpty(row: Cell[]): boolean {
  return row.every((c) => c === "" || c === undefined || c === null || (typeof c === "string" && c.trim() === ""));
}

function parseBoolCell(raw: Cell): boolean {
  if (typeof raw === "number") return raw !== 0;
  const s = String(raw).trim().toLowerCase();
  return s === "true" || s === "1" || s === "x" || s === "✓" || s === "yes" || s === "ya";
}

function convertToBase(rawNum: number, u: { factor: number; offset?: number }): number {
  return rawNum * u.factor + (u.offset ?? 0);
}

function numbersMatch(origBase: TableCellValue, nextBase: number): boolean {
  if (typeof origBase !== "number" || !Number.isFinite(origBase)) return false;
  if (origBase === nextBase) return true;
  const tol = Math.max(1e-12, Math.abs(origBase) * 1e-12);
  return Math.abs(origBase - nextBase) <= tol;
}

/** The file's values on a model row, numbers equal within the round trip kept as in the model. */
function snapToModel(orig: TableRow, values: RowValues, fields: ReadonlySet<string>): RowValues {
  const out: RowValues = { ...orig.values };
  for (const field of fields) {
    const v = values[field];
    out[field] = typeof v === "number" && numbersMatch(orig.values[field], v) ? orig.values[field] : v;
  }
  return out;
}

/**
 * Which model row each file row stands for, in a table whose rows have no name: first the rows with equal
 * values, then those with equal words (all but the numbers), in order. The rest pair in order only when the
 * file has as many rows as the model (none taken out) or the rows not in it are deleted; else they are new.
 * `unclear`: numbers of the file rows that could stand for more than one row, the others being left.
 */
function pairRows(
  def: TableDef,
  fields: ReadonlySet<string>,
  fileRows: readonly { rowNum: number; values: RowValues }[],
  modelRows: readonly TableRow[],
  missingRows: MissingRowsMode,
): { of: (TableRow | null)[]; unclear: number[] } {
  const cols = def.columns.filter((c) => fields.has(c.field) && c.readOnly !== true);
  const sig = (v: RowValues, numbers: boolean) =>
    cols
      .filter((c) => numbers || c.kind !== "number")
      .map((c) => {
        const x = v[c.field];
        if (c.kind === "bool") return x ? "1" : "0";
        if (typeof x === "number") return x === 0 ? "0" : x.toPrecision(10);
        return x === undefined || x === null ? "" : String(x).trim();
      })
      .join("\x00");
  const of: (TableRow | null)[] = fileRows.map(() => null);
  const used = new Set<TableRow>();
  const take = (i: number, row: TableRow) => {
    of[i] = row;
    used.add(row);
  };
  const unclear: number[] = [];
  for (const numbers of [true, false]) {
    const free = new Map<string, TableRow[]>();
    for (const row of modelRows) {
      if (used.has(row)) continue;
      const k = sig(row.values, numbers);
      const list = free.get(k);
      if (list) list.push(row);
      else free.set(k, [row]);
    }
    const open = new Map<string, number[]>();
    fileRows.forEach((r, i) => {
      if (of[i]) return;
      const k = sig(r.values, numbers);
      if (!free.has(k)) return;
      const list = open.get(k);
      if (list) list.push(i);
      else open.set(k, [i]);
    });
    for (const [k, list] of open) {
      const rows = free.get(k)!;
      if (!numbers && missingRows === "leave" && rows.length > list.length) {
        unclear.push(...list.map((i) => fileRows[i].rowNum));
        continue;
      }
      list.slice(0, rows.length).forEach((i, n) => take(i, rows[n]));
    }
  }
  if (missingRows === "delete" || fileRows.length === modelRows.length) {
    const rest = modelRows.filter((r) => !used.has(r));
    let n = 0;
    for (let i = 0; i < of.length && n < rest.length; i++) if (!of[i]) take(i, rest[n++]);
  }
  return { of, unclear };
}

// ── Main sheet-to-change planner ────────────────────────────────────────────────────────────────

export function planSheetImport(
  sheet: ReadSheet,
  model: Model,
  system: UnitSystem,
  missingRows: MissingRowsMode = "leave",
): SheetImportSummary {
  const rows = sheet.rows;
  if (!rows.length) {
    return { sheetName: sheet.name, tableId: null, changed: 0, added: 0, deleted: 0, unchanged: 0, errors: [], change: null };
  }

  const firstCell = typeof rows[0]?.[0] === "string" ? rows[0][0].trim() : "";
  const hasTitleRow = /^table\s*:/i.test(firstCell);
  const def = matchTableDef(sheet.name, hasTitleRow ? firstCell : null);
  if (!def) {
    return { sheetName: sheet.name, tableId: null, changed: 0, added: 0, deleted: 0, unchanged: 0, errors: [], change: null };
  }

  const headerRowIdx = hasTitleRow ? 1 : 0;
  const headerRow = rows[headerRowIdx] ?? [];
  const errors: string[] = [];

  const { matched: matchedCols, unclear } = matchColumns(def, headerRow);
  for (const u of unclear) {
    const names = u.cols.map((c) => `"${heading(c, getLang())}"`).join(", ");
    errors.push(t("tbl.imp.unclearColumn", { sheet: sheet.name, col: u.headerText, names }));
  }

  if (!matchedCols.length) {
    if (!errors.length) errors.push(t("tbl.imp.noColumns", { sheet: sheet.name }));
    return { sheetName: sheet.name, tableId: def.id, changed: 0, added: 0, deleted: 0, unchanged: 0, errors, change: null };
  }

  // Detect units row.
  let dataStartIdx = headerRowIdx + 1;
  let unitsRow: Cell[] | null = null;
  if (hasTitleRow) {
    unitsRow = rows[headerRowIdx + 1] ?? [];
    dataStartIdx = headerRowIdx + 2;
  } else if (rows[headerRowIdx + 1]) {
    const cand = rows[headerRowIdx + 1];
    // Heuristic: if any quantity column has a recognized unit and the first non-quantity column is blank, treat as units row.
    const hasUnitMatch = matchedCols.some((mc) => mc.col.quantity && resolveUnit(mc.col.quantity, String(cand[mc.sheetCol] ?? "")) !== null);
    const keyColBlank = matchedCols.every((mc) => mc.col.quantity || String(cand[mc.sheetCol] ?? "").trim() === "");
    if (hasUnitMatch && keyColBlank) {
      unitsRow = cand;
      dataStartIdx = headerRowIdx + 2;
    }
  }

  // Resolve unit conversion for each matched quantity column.
  const colUnits = new Map<string, { factor: number; offset?: number }>();
  for (const mc of matchedCols) {
    if (!mc.col.quantity) continue;
    const unitCell = unitsRow ? String(unitsRow[mc.sheetCol] ?? "").trim() : "";
    const unitStr = unitCell || mc.inlineUnit || "";
    if (!unitStr) {
      const u = unitOf(mc.col.quantity, system);
      colUnits.set(mc.col.field, { factor: u.factor, offset: u.offset });
    } else {
      const resolved = resolveUnit(mc.col.quantity, unitStr);
      if (!resolved) {
        errors.push(t("tbl.imp.unknownUnit", { sheet: sheet.name, col: mc.headerText, unit: unitStr }));
      } else {
        colUnits.set(mc.col.field, resolved);
      }
    }
  }
  if (errors.length) {
    return { sheetName: sheet.name, tableId: def.id, changed: 0, added: 0, deleted: 0, unchanged: 0, errors, change: null };
  }

  const modelRows = def.rows(model);
  const modelByKey = new Map<string, TableRow>(modelRows.map((r) => [r.key, r]));
  const touchedFields = new Set(matchedCols.map((mc) => mc.col.field));

  // Parse data rows.
  const parsedRows: { rowNum: number; values: RowValues }[] = [];
  for (let r = dataStartIdx; r < rows.length; r++) {
    const row = rows[r];
    if (!row || isRowEmpty(row)) continue;
    const values: RowValues = {};
    for (const mc of matchedCols) {
      if (mc.col.readOnly === true) continue;
      const raw = row[mc.sheetCol];
      if (raw === undefined || raw === null || (typeof raw === "string" && raw.trim() === "")) {
        values[mc.col.field] = mc.col.kind === "bool" ? false : undefined;
        continue;
      }
      if (mc.col.kind === "bool") {
        values[mc.col.field] = parseBoolCell(raw);
      } else if (mc.col.kind === "number") {
        const num = typeof raw === "number" ? raw : Number(String(raw).trim());
        if (!Number.isFinite(num)) {
          errors.push(t("tbl.imp.badNumber", { sheet: sheet.name, row: r + 1, col: mc.headerText, raw: String(raw) }));
          continue;
        }
        const unit = colUnits.get(mc.col.field);
        values[mc.col.field] = unit ? convertToBase(num, unit) : num;
      } else {
        values[mc.col.field] = String(raw).trim();
      }
    }
    parsedRows.push({ rowNum: r + 1, values });
  }
  if (errors.length) {
    return { sheetName: sheet.name, tableId: def.id, changed: 0, added: 0, deleted: 0, unchanged: 0, errors, change: null };
  }

  // Match parsed rows against modelRows.
  const editedRows: EditedRow[] = [];
  const matchedKeys = new Set<string>();
  const isPositional = !def.keyField && !["restraints", "springs", "frameModifiers", "areaModifiers", "wallLabelAssignments", "groupAssignments"].includes(def.id);

  if (isPositional) {
    // Rows without a name of their own (jointLoads, frameLoads, areaLoads, loadCases, loadCombinations).
    const pairs = pairRows(def, touchedFields, parsedRows, modelRows, missingRows);
    for (const n of pairs.unclear) errors.push(t("tbl.imp.unclearRow", { sheet: sheet.name, row: n }));
    if (errors.length) {
      return { sheetName: sheet.name, tableId: def.id, changed: 0, added: 0, deleted: 0, unchanged: 0, errors, change: null };
    }
    parsedRows.forEach((pr, i) => {
      const orig = pairs.of[i];
      if (orig) {
        matchedKeys.add(orig.key);
        editedRows.push({ key: orig.key, values: snapToModel(orig, pr.values, touchedFields), touched: touchedFields });
      } else {
        editedRows.push({ key: null, values: pr.values });
      }
    });
  } else {
    for (const pr of parsedRows) {
      const natKey = naturalRowKey(def, pr.values);
      const orig = natKey !== null && !matchedKeys.has(natKey) ? modelByKey.get(natKey) : undefined;
      if (orig) {
        matchedKeys.add(orig.key);
        editedRows.push({ key: orig.key, values: snapToModel(orig, pr.values, touchedFields), touched: touchedFields });
      } else {
        editedRows.push({ key: null, values: pr.values });
      }
    }
  }

  // Handle rows in model that were absent from the sheet.
  for (const mr of modelRows) {
    if (matchedKeys.has(mr.key)) continue;
    const isReadOnlyRow = def.rowReadOnly ? def.rowReadOnly(mr, model) : false;
    if (missingRows === "leave" || isReadOnlyRow || def.allowRemove === false) {
      // Preserve untouched row so diffTable does not emit it in `remove`.
      editedRows.push({ key: mr.key, values: mr.values, touched: new Set<string>() });
    }
  }

  const change = diffTable(def, modelRows, editedRows);
  const changed = change.set.length;
  const added = change.add.length;
  const deleted = change.remove.length;
  const unchanged = matchedKeys.size - changed;

  return {
    sheetName: sheet.name,
    tableId: def.id,
    changed,
    added,
    deleted,
    unchanged,
    errors: [],
    change,
  };
}

export function planWorkbookImport(
  sheets: readonly ReadSheet[],
  model: Model,
  system: UnitSystem,
  missingRows: MissingRowsMode = "leave",
): WorkbookImportPlan {
  const summaries = sheets.map((s) => planSheetImport(s, model, system, missingRows));
  const hasErrors = summaries.some((s) => s.errors.length > 0);
  const changes = summaries
    .filter((s) => s.change && (s.change.set.length > 0 || s.change.add.length > 0 || s.change.remove.length > 0))
    .map((s) => s.change!);
  return { sheets: summaries, changes, hasErrors };
}
