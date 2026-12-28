// Preview and Apply panel for "Import from Excel" (STEP 25).

import { useMemo, useState } from "react";
import { runCommand } from "../../commands/registry";
import { t, type Key } from "../../i18n";
import { backend } from "../../ipc/backend";
import { applyTableChanges } from "../../model/tables/apply";
import type { Model } from "../../model/types";
import { useStore } from "../../state/store";
import { unitSystemOf } from "../../units/units";
import { TABLE_LABEL, type TableId } from "./tableData";
import { planWorkbookImport, type MissingRowsMode } from "./xlsxImport";
import type { ReadSheet } from "./xlsxRead";

export interface ImportExcelPanelProps {
  fileName: string;
  sheets: readonly ReadSheet[] | null;
  readError: string | null;
  model: Model;
  onClose: () => void;
}

export function ImportExcelPanel(props: ImportExcelPanelProps) {
  const { fileName, sheets, readError, model, onClose } = props;
  const [missingRows, setMissingRows] = useState<MissingRowsMode>("leave");
  const system = unitSystemOf(model.units);

  const plan = useMemo(
    () => (sheets ? planWorkbookImport(sheets, model, system, missingRows) : null),
    [sheets, model, system, missingRows],
  );

  // Dry-run model validation so errors are shown before Apply.
  const validation = useMemo(() => {
    if (!plan || plan.hasErrors || !plan.changes.length) return null;
    return applyTableChanges(model, plan.changes);
  }, [plan, model]);

  const modelErrors = validation && !validation.ok ? validation.errors : [];
  const hasAnyErrors = Boolean(readError || plan?.hasErrors || modelErrors.length > 0);
  const canApply = Boolean(plan && !hasAnyErrors && plan.changes.length > 0);

  const handleApply = async () => {
    if (!plan || !canApply) return;
    if (useStore.getState().results !== null) {
      const okDrop = await backend.confirm(t("tbl.dropResultsAsk"), t("tbl.dropResultsTitle"));
      if (!okDrop) return;
    }
    runCommand("table.applyMany", { changes: plan.changes });
    useStore.getState().notify(t("tbl.importDone", { n: plan.changes.length }));
    onClose();
  };

  const labelOf = (tableId: string | null, sheetName: string) => {
    if (!tableId) return `${sheetName} (${t("tbl.importSkipped")})`;
    const key = TABLE_LABEL[tableId as TableId];
    return key ? t(key as Key) : tableId;
  };

  return (
    <div className="import-excel-panel" data-testid="tbl-import-panel">
      <div className="row" style={{ justifyContent: "space-between", alignItems: "center", marginBottom: 8 }}>
        <strong>{t("tbl.importTitle", { file: fileName })}</strong>
        <div className="row" style={{ gap: 8 }}>
          <button
            className="primary"
            disabled={!canApply}
            onClick={() => void handleApply()}
            data-testid="tbl-import-apply"
          >
            {t("tbl.apply")}
          </button>
          <button onClick={onClose} data-testid="tbl-import-cancel">
            {t("dlg.cancel")}
          </button>
        </div>
      </div>

      {readError && (
        <p className="error" data-testid="tbl-import-error">
          {readError}
        </p>
      )}

      {plan && (
        <>
          <div className="row" style={{ gap: 16, alignItems: "center", marginBottom: 10 }}>
            <span>{t("tbl.importMissingLabel")}:</span>
            <label style={{ display: "inline-flex", gap: 4, alignItems: "center" }}>
              <input
                type="radio"
                name="import-missing-rows"
                value="leave"
                checked={missingRows === "leave"}
                onChange={() => setMissingRows("leave")}
                data-testid="tbl-import-missing-leave"
              />
              {t("tbl.importMissingLeave")}
            </label>
            <label style={{ display: "inline-flex", gap: 4, alignItems: "center" }}>
              <input
                type="radio"
                name="import-missing-rows"
                value="delete"
                checked={missingRows === "delete"}
                onChange={() => setMissingRows("delete")}
                data-testid="tbl-import-missing-delete"
              />
              {t("tbl.importMissingDelete")}
            </label>
          </div>

          {plan.sheets.every((s) => s.tableId === null) ? (
            <p className="hint note">{t("tbl.importNoEditable")}</p>
          ) : (
            <div className="table-wrap" style={{ maxHeight: 280 }}>
              <table className="data" data-testid="tbl-import-summary">
                <thead>
                  <tr>
                    <th>{t("tbl.importColTable")}</th>
                    <th>{t("tbl.importColChanged")}</th>
                    <th>{t("tbl.importColAdded")}</th>
                    <th>{t("tbl.importColDeleted")}</th>
                    <th>{t("tbl.importColUnchanged")}</th>
                    <th>{t("tbl.importColErrors")}</th>
                  </tr>
                </thead>
                <tbody>
                  {plan.sheets.map((s, idx) => (
                    <tr key={`${s.sheetName}-${idx}`}>
                      <td>{labelOf(s.tableId, s.sheetName)}</td>
                      <td className="num">{s.tableId ? s.changed : "—"}</td>
                      <td className="num">{s.tableId ? s.added : "—"}</td>
                      <td className="num">{s.tableId ? s.deleted : "—"}</td>
                      <td className="num">{s.tableId ? s.unchanged : "—"}</td>
                      <td className="num">{s.errors.length}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {plan.sheets.some((s) => s.errors.length > 0) && (
            <ul className="error" style={{ marginTop: 8 }} data-testid="tbl-import-errors">
              {plan.sheets.flatMap((s) =>
                s.errors.map((err, i) => <li key={`${s.sheetName}-err-${i}`}>{err}</li>),
              )}
            </ul>
          )}

          {modelErrors.length > 0 && (
            <ul className="error" style={{ marginTop: 8 }} data-testid="tbl-import-model-errors">
              {modelErrors.slice(0, 20).map((e, i) => (
                <li key={`merr-${i}`}>
                  {e.key}
                  {e.field ? ` (${e.field})` : ""}: {e.message}
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </div>
  );
}
