// Editable spreadsheet-like grid beside Grid in TablesDialog.

import { useEffect, useMemo, useRef, useState } from "react";
import { t } from "../../i18n";
import type { TableDef, TableError } from "../../model/tables/types";
import type { Model } from "../../model/types";
import { useUnits } from "../../units/useUnits";
import {
  applyCellEdit,
  columnHeader,
  formatCellDisplay,
  isCellReadOnly,
  resolveChoices,
  type EditGridRow,
} from "./editHelpers";
import "./EditGrid.css";

const ROW_HEIGHT = 26;
const ALL_ROWS = 400;

export interface EditGridProps {
  def: TableDef;
  model: Model;
  rows: EditGridRow[];
  onChange: (nextRows: EditGridRow[]) => void;
  errors?: readonly TableError[];
  focusTarget?: { rowId: string; field: string; seq: number } | null;
  selectedRowIds?: ReadonlySet<string>;
  onSelectRows?: (next: Set<string>) => void;
  onActiveColChange?: (field: string) => void;
  onPasteText?: (text: string, startViewIdx: number, startColIdx: number, viewIndices: number[]) => void;
  onCopyRequest?: (viewIndices: number[], activePos: { viewIdx: number; colIdx: number } | null) => void;
}

type SortBy = { col: number; dir: 1 | -1 };

export function EditGrid(props: EditGridProps) {
  const { def, model, rows, onChange, errors, focusTarget, selectedRowIds, onSelectRows } = props;
  const U = useUnits();
  const cols = def.columns;
  const heads = useMemo(() => cols.map((c) => columnHeader(c, U)), [cols, U]);

  const [sort, setSort] = useState<SortBy | null>(null);
  const [filters, setFilters] = useState<string[]>(() => cols.map(() => ""));
  const [active, setActive] = useState<{ rowId: string; col: number } | null>(null);
  const [editing, setEditing] = useState<{ rowId: string; col: number; draft: string } | null>(null);

  useEffect(() => {
    if (active && props.onActiveColChange && cols[active.col]) {
      props.onActiveColChange(cols[active.col].field);
    }
  }, [active?.col]); // eslint-disable-line react-hooks/exhaustive-deps

  const wrapRef = useRef<HTMLDivElement>(null);
  const editorRef = useRef<HTMLInputElement | HTMLSelectElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 600 });

  // Build error lookup by `${rowId}\0${field}`.
  const errorMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const e of errors ?? []) {
      const k = `${e.key}\0${e.field}`;
      if (!map.has(k)) map.set(k, e.message);
    }
    return map;
  }, [errors]);

  // View order: filter and sort, keeping the row currently being edited visible and pinned in place.
  const order = useMemo(() => {
    const activeFilters = filters.map((f) => f.trim().toLowerCase());
    const idx: number[] = [];
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i];
      if (editing && r.rowId === editing.rowId) {
        idx.push(i);
        continue;
      }
      let keep = true;
      for (let c = 0; c < cols.length; c++) {
        const f = activeFilters[c];
        if (!f) continue;
        const shown = formatCellDisplay(r.values[cols[c].field], cols[c], U).toLowerCase();
        if (!shown.includes(f)) {
          keep = false;
          break;
        }
      }
      if (keep) idx.push(i);
    }
    if (sort) {
      const col = cols[sort.col];
      const dir = sort.dir;
      const pinnedId = editing?.rowId ?? null;
      const pinnedPos = pinnedId ? idx.findIndex((i) => rows[i].rowId === pinnedId) : -1;
      const pinnedRowIndex = pinnedPos >= 0 ? idx[pinnedPos] : -1;
      const sortable = pinnedPos >= 0 ? idx.filter((_, p) => p !== pinnedPos) : idx;
      sortable.sort((ai, bi) => {
        const av = rows[ai].values[col.field];
        const bv = rows[bi].values[col.field];
        if (typeof av === "number" && typeof bv === "number") return (av - bv) * dir;
        return formatCellDisplay(av, col, U).localeCompare(formatCellDisplay(bv, col, U)) * dir;
      });
      if (pinnedPos >= 0) {
        sortable.splice(Math.min(pinnedPos, sortable.length), 0, pinnedRowIndex);
      }
      return sortable;
    }
    return idx;
  }, [rows, cols, filters, sort, U, editing?.rowId]);

  const rowIndexById = useMemo(() => {
    const m = new Map<string, number>();
    rows.forEach((r, i) => m.set(r.rowId, i));
    return m;
  }, [rows]);

  // Focus a specific cell when requested (e.g. clicking an error item).
  useEffect(() => {
    if (!focusTarget) return;
    const c = cols.findIndex((x) => x.field === focusTarget.field);
    const colIdx = c >= 0 ? c : 0;
    setActive({ rowId: focusTarget.rowId, col: colIdx });
    setEditing(null);
    const viewPos = order.findIndex((i) => rows[i].rowId === focusTarget.rowId);
    if (viewPos >= 0 && wrapRef.current) {
      wrapRef.current.scrollTop = Math.max(0, viewPos * ROW_HEIGHT - 80);
    }
  }, [focusTarget]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (editing && editorRef.current) {
      editorRef.current.focus();
      if (editorRef.current instanceof HTMLInputElement) editorRef.current.select();
    }
  }, [editing?.rowId, editing?.col]); // eslint-disable-line react-hooks/exhaustive-deps

  const virtual = order.length > ALL_ROWS;
  const first = virtual ? Math.max(0, Math.floor(scroll.top / ROW_HEIGHT) - 10) : 0;
  const last = virtual ? Math.min(order.length, first + Math.ceil(scroll.height / ROW_HEIGHT) + 30) : order.length;

  const commitEdit = (ed: { rowId: string; col: number; draft: string } | null) => {
    if (!ed) return;
    const rIdx = rowIndexById.get(ed.rowId);
    if (rIdx !== undefined) {
      const next = applyCellEdit(rows, rIdx, cols[ed.col], ed.draft, U);
      if (next !== rows) onChange(next);
    }
    setEditing(null);
  };

  const startEdit = (rowId: string, colIdx: number, initialDraft?: string) => {
    const rIdx = rowIndexById.get(rowId);
    if (rIdx === undefined) return;
    const row = rows[rIdx];
    const col = cols[colIdx];
    if (isCellReadOnly(def, col, row, model)) return;
    if (col.kind === "bool") {
      const nextVal = !row.values[col.field];
      onChange(applyCellEdit(rows, rIdx, col, nextVal ? "true" : "false", U));
      return;
    }
    const draft = initialDraft ?? formatCellDisplay(row.values[col.field], col, U);
    setActive({ rowId, col: colIdx });
    setEditing({ rowId, col: colIdx, draft });
  };

  const moveActive = (dRow: number, dCol: number) => {
    if (!active || order.length === 0) return;
    const vIdx = order.findIndex((i) => rows[i].rowId === active.rowId);
    if (vIdx < 0) return;
    let nextV = vIdx + dRow;
    let nextC = active.col + dCol;
    if (nextC >= cols.length) {
      nextC = 0;
      nextV += 1;
    } else if (nextC < 0) {
      nextC = cols.length - 1;
      nextV -= 1;
    }
    nextV = Math.max(0, Math.min(order.length - 1, nextV));
    nextC = Math.max(0, Math.min(cols.length - 1, nextC));
    setActive({ rowId: rows[order[nextV]].rowId, col: nextC });
  };

  const handleTableKeyDown = (e: React.KeyboardEvent) => {
    if (editing) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c" && props.onCopyRequest) {
      e.preventDefault();
      const vIdx = active ? order.findIndex((i) => rows[i].rowId === active.rowId) : -1;
      props.onCopyRequest(order, active && vIdx >= 0 ? { viewIdx: vIdx, colIdx: active.col } : null);
      return;
    }
    if (!active) return;
    if (e.key === "ArrowDown") { e.preventDefault(); moveActive(1, 0); }
    else if (e.key === "ArrowUp") { e.preventDefault(); moveActive(-1, 0); }
    else if (e.key === "ArrowRight") { e.preventDefault(); moveActive(0, 1); }
    else if (e.key === "ArrowLeft") { e.preventDefault(); moveActive(0, -1); }
    else if (e.key === "Tab") { e.preventDefault(); moveActive(0, e.shiftKey ? -1 : 1); }
    else if (e.key === "Enter" || e.key === "F2") {
      e.preventDefault();
      startEdit(active.rowId, active.col);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      startEdit(active.rowId, active.col, e.key);
    }
  };

  const handleEditorKeyDown = (e: React.KeyboardEvent) => {
    if (!editing) return;
    if (e.key === "Escape") {
      e.preventDefault();
      setEditing(null);
    } else if (e.key === "Enter") {
      e.preventDefault();
      commitEdit(editing);
      moveActive(1, 0);
    } else if (e.key === "Tab") {
      e.preventDefault();
      commitEdit(editing);
      moveActive(0, e.shiftKey ? -1 : 1);
    }
  };

  const handlePaste = (e: React.ClipboardEvent) => {
    if (editing || !active || !props.onPasteText) return;
    const text = e.clipboardData.getData("text/plain");
    if (!text) return;
    e.preventDefault();
    const vIdx = order.findIndex((i) => rows[i].rowId === active.rowId);
    if (vIdx >= 0) props.onPasteText(text, vIdx, active.col, order);
  };

  const toggleRowSelect = (rowId: string, shift: boolean) => {
    if (!onSelectRows) return;
    const next = new Set(selectedRowIds ?? []);
    if (shift && active) {
      const a = order.findIndex((i) => rows[i].rowId === active.rowId);
      const b = order.findIndex((i) => rows[i].rowId === rowId);
      if (a >= 0 && b >= 0) {
        const [lo, hi] = a < b ? [a, b] : [b, a];
        for (let k = lo; k <= hi; k++) next.add(rows[order[k]].rowId);
        onSelectRows(next);
        return;
      }
    }
    if (next.has(rowId)) next.delete(rowId);
    else next.add(rowId);
    onSelectRows(next);
  };

  const clickHead = (k: number) => setSort((s) => (s?.col !== k ? { col: k, dir: 1 } : s.dir === 1 ? { col: k, dir: -1 } : null));

  return (
    <div
      className="table-wrap"
      ref={wrapRef}
      tabIndex={0}
      onKeyDown={handleTableKeyDown}
      onPaste={handlePaste}
      onScroll={(e) => virtual && setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
    >
      <table className="data edit-grid" data-testid={`edit-table-${def.id}`}>
        <thead>
          <tr>
            {onSelectRows && <th className="row-sel-cell">#</th>}
            {heads.map((h, k) => (
              <th key={cols[k].field} aria-sort={sort?.col === k ? (sort.dir === 1 ? "ascending" : "descending") : "none"}>
                <button className="sort-head" title={t("tbl.sortTitle")} onClick={() => clickHead(k)}>
                  {h} {sort?.col === k ? (sort.dir === 1 ? "▲" : "▼") : ""}
                </button>
              </th>
            ))}
          </tr>
          <tr className="filters">
            {onSelectRows && <th />}
            {heads.map((h, k) => (
              <th key={cols[k].field}>
                <input
                  aria-label={t("tbl.filter", { col: h })}
                  placeholder={t("tbl.filterHint")}
                  value={filters[k] ?? ""}
                  onChange={(e) => {
                    const v = e.target.value;
                    setFilters((f) => f.map((x, j) => (j === k ? v : x)));
                    wrapRef.current?.scrollTo({ top: 0 });
                  }}
                />
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {first > 0 && <tr className="spacer" aria-hidden style={{ height: first * ROW_HEIGHT }} />}
          {order.slice(first, last).map((rIdx, slicePos) => {
            const row = rows[rIdx];
            const isSel = selectedRowIds?.has(row.rowId) ?? false;
            const rowClasses = [
              row.key === null ? "row-added" : "",
              row.deleted ? "row-deleted" : "",
              isSel ? "row-selected" : "",
            ]
              .filter(Boolean)
              .join(" ");
            return (
              <tr key={row.rowId} className={rowClasses || undefined} style={virtual ? { height: ROW_HEIGHT } : undefined}>
                {onSelectRows && (
                  <td
                    className="row-sel-cell"
                    onClick={(e) => toggleRowSelect(row.rowId, e.shiftKey)}
                    title={row.deleted ? "−" : row.key === null ? "+" : row.touched.size > 0 ? "*" : ""}
                  >
                    {row.deleted ? "−" : row.key === null ? "+" : row.touched.size > 0 ? "*" : first + slicePos + 1}
                  </td>
                )}
                {cols.map((col, cIdx) => {
                  const ro = isCellReadOnly(def, col, row, model);
                  const isActive = active?.rowId === row.rowId && active.col === cIdx;
                  const isEditing = editing?.rowId === row.rowId && editing.col === cIdx;
                  const errMsg = errorMap.get(`${row.rowId}\0${col.field}`) ?? (cIdx === 0 ? errorMap.get(`${row.rowId}\0`) : undefined);
                  const changed = row.key !== null && row.touched.has(col.field);
                  const tdClass = [
                    col.kind === "number" ? "num" : "",
                    ro ? "cell-ro" : "",
                    changed ? "cell-changed" : "",
                    isActive ? "cell-active" : "",
                    errMsg ? "cell-error" : "",
                  ]
                    .filter(Boolean)
                    .join(" ");
                  const shown = formatCellDisplay(row.values[col.field], col, U);
                  const choices = isEditing && (col.kind === "words" || col.kind === "names") ? resolveChoices(col, model, row) : [];

                  return (
                    <td
                      key={col.field}
                      className={tdClass || undefined}
                      title={errMsg}
                      data-row-id={row.rowId}
                      data-field={col.field}
                      onClick={() => {
                        if (editing && (editing.rowId !== row.rowId || editing.col !== cIdx)) {
                          commitEdit(editing);
                        }
                        setActive({ rowId: row.rowId, col: cIdx });
                        if (col.kind === "bool" && !ro) startEdit(row.rowId, cIdx);
                      }}
                      onDoubleClick={() => startEdit(row.rowId, cIdx)}
                    >
                      {isEditing ? (
                        choices.length > 0 ? (
                          <select
                            ref={editorRef as React.RefObject<HTMLSelectElement>}
                            className="cell-editor"
                            value={editing.draft}
                            onChange={(e) => {
                              const nextEd = { ...editing, draft: e.target.value };
                              commitEdit(nextEd);
                            }}
                            onBlur={() => commitEdit(editing)}
                            onKeyDown={handleEditorKeyDown}
                          >
                            {!choices.includes(editing.draft) && <option value={editing.draft}>{editing.draft}</option>}
                            {choices.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : (
                          <input
                            ref={editorRef as React.RefObject<HTMLInputElement>}
                            className="cell-editor"
                            value={editing.draft}
                            onChange={(e) => setEditing({ ...editing, draft: e.target.value })}
                            onBlur={() => commitEdit(editing)}
                            onKeyDown={handleEditorKeyDown}
                          />
                        )
                      ) : (
                        <span className="cell-text">{shown}</span>
                      )}
                    </td>
                  );
                })}
              </tr>
            );
          })}
          {last < order.length && <tr className="spacer" aria-hidden style={{ height: (order.length - last) * ROW_HEIGHT }} />}
        </tbody>
      </table>
    </div>
  );
}
