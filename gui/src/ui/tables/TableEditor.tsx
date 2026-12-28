// Wrapper around EditGrid managing row additions, deletions, fill-down, cell undo, errors, and Apply/Cancel.

import { useEffect, useMemo, useRef, useState } from "react";
import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { backend } from "../../ipc/backend";
import { applyTableChange } from "../../model/tables/apply";
import { changedOutside, diffTable, isEmptyChange } from "../../model/tables/diff";
import type { TableDef, TableError } from "../../model/tables/types";
import type { Model } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { EditGrid } from "./EditGrid";
import { applyPasteBlock, formatCopyTsv } from "./paste";
import {
  addBlankRow,
  buildEditRows,
  columnHeader,
  fillDownColumn,
  resolveErrorRowId,
  toggleDeleteRows,
  type EditGridRow,
} from "./editHelpers";

export interface TableEditorProps {
  def: TableDef;
  model: Model;
  onExit: () => void;
  onDirtyChange?: (dirty: boolean) => void;
}

export function TableEditor(props: TableEditorProps) {
  const { def, model, onExit, onDirtyChange } = props;
  const U = useUnits();

  const [rows, setRows] = useState<EditGridRow[]>(() => buildEditRows(def, model));
  const [undoStack, setUndoStack] = useState<EditGridRow[][]>([]);
  const [selectedRowIds, setSelectedRowIds] = useState<Set<string>>(() => new Set());
  const [activeField, setActiveField] = useState<string>(def.columns[0]?.field ?? "");
  const [errors, setErrors] = useState<TableError[]>([]);
  const [focusTarget, setFocusTarget] = useState<{ rowId: string; field: string; seq: number } | null>(null);
  const addSeq = useRef(0);
  const focusSeq = useRef(0);
  const baseModelRef = useRef<Model>(model);
  const applyingRef = useRef(false);

  // The model's rows the edit started from: what the user changed is measured against these, also when the
  // model has changed outside since.
  const [baseRows, setBaseRows] = useState(() => def.rows(model));
  const change = useMemo(() => diffTable(def, baseRows, rows), [def, baseRows, rows]);
  const dirty = !isEmptyChange(change);
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  // Guard against external model changes or opening another model while editing.
  useEffect(() => {
    if (model === baseModelRef.current) return;
    if (applyingRef.current) {
      baseModelRef.current = model;
      applyingRef.current = false;
      return;
    }
    if (!dirtyRef.current) {
      baseModelRef.current = model;
      setBaseRows(def.rows(model));
      setRows(buildEditRows(def, model));
      setUndoStack([]);
      setErrors([]);
      return;
    }
    let cancelled = false;
    void backend.confirm(t("tbl.externalChangeAsk"), t("tbl.externalChangeTitle")).then((ok) => {
      if (cancelled || !ok) return;
      baseModelRef.current = model;
      setBaseRows(def.rows(model));
      setRows(buildEditRows(def, model));
      setUndoStack([]);
      setErrors([]);
    });
    return () => {
      cancelled = true;
    };
  }, [model, def]);

  const commitRows = (next: EditGridRow[]) => {
    setUndoStack((s) => [...s.slice(-99), rows]);
    setRows(next);
    if (errors.length > 0) setErrors([]);
  };

  // Ctrl+Z inside the editor takes back the last cell/row change.
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !e.shiftKey) {
      if (undoStack.length > 0) {
        e.preventDefault();
        e.stopPropagation();
        const prev = undoStack[undoStack.length - 1];
        setUndoStack((s) => s.slice(0, -1));
        setRows(prev);
        setErrors([]);
      }
    }
  };

  const handleAddRow = () => {
    const seq = addSeq.current++;
    const next = addBlankRow(def, rows, seq);
    commitRows(next);
    const added = next[next.length - 1];
    focusSeq.current += 1;
    setFocusTarget({ rowId: added.rowId, field: def.columns[0]?.field ?? "", seq: focusSeq.current });
  };

  const handleDeleteSelected = () => {
    if (selectedRowIds.size === 0) return;
    commitRows(toggleDeleteRows(rows, selectedRowIds));
    setSelectedRowIds(new Set());
  };

  const handleFillDown = () => {
    if (selectedRowIds.size < 2 || !activeField) return;
    commitRows(fillDownColumn(def, rows, selectedRowIds, activeField, model));
  };

  const handleCopyRequest = (viewIndices: number[], activePos: { viewIdx: number; colIdx: number } | null) => {
    const text = formatCopyTsv(def, rows, viewIndices, selectedRowIds, activePos, U);
    if (!text) return;
    void navigator.clipboard.writeText(text).then(
      () => useStore.getState().notify(t("tbl.copied")),
      () => useStore.getState().notify(t("tbl.copyFailed"), "error"),
    );
  };

  const handlePasteText = (text: string, startViewIdx: number, startColIdx: number, viewIndices: number[]) => {
    const res = applyPasteBlock(def, rows, model, U, text, startViewIdx, startColIdx, viewIndices, addSeq.current);
    if (!res.ok) {
      setErrors(res.errors);
      const first = res.errors[0];
      if (first && first.key) {
        focusSeq.current += 1;
        setFocusTarget({ rowId: first.key, field: first.field || def.columns[0]?.field || "", seq: focusSeq.current });
      }
      return;
    }
    addSeq.current = res.nextSeq;
    commitRows(res.rows);
  };

  const handleApply = async () => {
    if (!dirty) {
      onExit();
      return;
    }
    const stale = model === baseModelRef.current ? [] : changedOutside(def, baseRows, def.rows(model), change);
    if (stale.length > 0) {
      setErrors(stale.map((key) => ({ key, field: "", message: t("tbl.err.changedOutside") })));
      return;
    }
    const check = applyTableChange(model, change);
    if (!check.ok) {
      const mapped = check.errors.map((e) => ({ ...e, key: resolveErrorRowId(rows, e.key) }));
      setErrors(mapped);
      const first = mapped[0];
      if (first) {
        focusSeq.current += 1;
        setFocusTarget({ rowId: first.key, field: first.field || def.columns[0]?.field || "", seq: focusSeq.current });
      }
      return;
    }
    if (useStore.getState().results !== null) {
      const okDrop = await backend.confirm(t("tbl.dropResultsAsk"), t("tbl.dropResultsTitle"));
      if (!okDrop) return;
    }
    applyingRef.current = true;
    if (runCommand("table.apply", change)) {
      useStore.getState().notify(t("tbl.applied"));
      onDirtyChange?.(false);
      onExit();
    } else {
      applyingRef.current = false;
    }
  };

  const handleCancel = async () => {
    if (dirty) {
      const ok = await backend.confirm(t("tbl.discardAsk"), t("tbl.discardTitle"));
      if (!ok) return;
    }
    onDirtyChange?.(false);
    onExit();
  };

  const colLabelByField = useMemo(() => {
    const m = new Map<string, string>();
    for (const c of def.columns) m.set(c.field, columnHeader(c, U));
    return m;
  }, [def.columns, U]);

  return (
    <div onKeyDown={handleKeyDown} data-testid={`table-editor-${def.id}`}>
      <div className="row table-tools">
        <span className="hint note">
          {t("tbl.editSummary", {
            changed: change.set.length,
            added: change.add.length,
            deleted: change.remove.length,
          })}
        </span>
        {def.allowAdd !== false && (
          <button onClick={handleAddRow} data-testid="tbl-add-row">
            {t("tbl.addRow")}
          </button>
        )}
        {def.allowRemove !== false && (
          <button disabled={selectedRowIds.size === 0} onClick={handleDeleteSelected} data-testid="tbl-delete-rows">
            {t("tbl.deleteRows")}
          </button>
        )}
        <button disabled={selectedRowIds.size < 2} onClick={handleFillDown} data-testid="tbl-fill-down">
          {t("tbl.fillDown")}
        </button>
        <button className="primary" onClick={() => void handleApply()} data-testid="tbl-apply">
          {t("tbl.apply")}
        </button>
        <button onClick={() => void handleCancel()} data-testid="tbl-cancel-edit">
          {t("tbl.cancelEdit")}
        </button>
      </div>

      {errors.length > 0 && (
        <div className="edit-errors-bar" data-testid="tbl-errors">
          <div>
            <strong>{t("tbl.errorsTitle", { n: errors.length })}</strong>
          </div>
          {errors.map((err, i) => (
            <button
              key={i}
              className="err-item"
              onClick={() => {
                focusSeq.current += 1;
                setFocusTarget({ rowId: err.key, field: err.field || def.columns[0]?.field || "", seq: focusSeq.current });
              }}
            >
              {err.key}
              {err.field ? ` · ${colLabelByField.get(err.field) ?? err.field}` : ""}: {err.message}
            </button>
          ))}
        </div>
      )}

      <EditGrid
        def={def}
        model={model}
        rows={rows}
        onChange={commitRows}
        errors={errors}
        focusTarget={focusTarget}
        selectedRowIds={selectedRowIds}
        onSelectRows={setSelectedRowIds}
        onActiveColChange={setActiveField}
        onCopyRequest={handleCopyRequest}
        onPasteText={handlePasteText}
      />
    </div>
  );
}
