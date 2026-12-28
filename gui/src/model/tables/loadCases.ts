// Editable table definition for Load Cases: linear static cases only (pattern and factor per row);
// every other case (nonlinear, staged, cracked, stiffness-from, etc.) is read-only here (STEP 19).

import { t } from "./helpers";
import { deleteLoadCase, setLoadCase } from "../ops/cases";
import { EditError } from "../ops/shared";
import type { Id, LoadCase, Model } from "../types";
import { editErrorText, mergeRowValues, reqNum, reqText } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

export function isEditableLinearStaticCase(c: LoadCase): boolean {
  return !c.nonlinear && !c.cracked && !c.stiffness_from && !c.stiffness;
}

function parseRowKey(key: string): { caseId: Id; index: number } | null {
  const sep = key.lastIndexOf("\0");
  if (sep < 0) return null;
  const caseId = key.slice(0, sep);
  const index = Number(key.slice(sep + 1));
  if (!Number.isInteger(index) || index < 0) return null;
  return { caseId, index };
}

function rowsOfCase(c: LoadCase): TableRow[] {
  if (c.loads.length === 0) {
    return [{ key: `${c.id}\x000`, values: { case: c.id, pattern: "", scale: 0 } }];
  }
  return c.loads.map((l, i) => ({
    key: `${c.id}\0${i}`,
    values: { case: c.id, pattern: l.pattern, scale: l.scale },
  }));
}

export const loadCasesTableDef: TableDef = {
  id: "loadCases",
  columns: [
    { field: "case", label: "col.case", kind: "text", required: true },
    {
      field: "pattern",
      label: "col.loadPattern",
      kind: "names",
      required: true,
      choices: (m) => m.load_patterns.map((p) => p.id),
    },
    { field: "scale", label: "df.comboScale", kind: "number", required: true },
  ],
  rowReadOnly(row: TableRow, model: Model): boolean {
    const parsed = parseRowKey(row.key);
    const id = parsed ? parsed.caseId : String(row.values.case ?? "");
    const c = model.load_cases.find((x) => x.id === id);
    return c ? !isEditableLinearStaticCase(c) : false;
  },
  rows(model: Model): TableRow[] {
    return model.load_cases.flatMap(rowsOfCase);
  },
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const caseById = new Map<Id, LoadCase>(draft.load_cases.map((c) => [c.id, c]));
    const patIds = new Set<Id>(draft.load_patterns.map((p) => p.id));
    const removedSet = new Set<string>(change.remove);

    // Map every existing row by key.
    const existingRows = new Map<string, { caseId: Id; editable: boolean; values: RowValues }>();
    for (const c of draft.load_cases) {
      const editable = isEditableLinearStaticCase(c);
      for (const r of rowsOfCase(c)) {
        existingRows.set(r.key, { caseId: c.id, editable, values: r.values });
      }
    }

    // Validate removals.
    for (const key of change.remove) {
      const ex = existingRows.get(key);
      if (!ex) {
        errors.push({ key, field: "case", message: t("tbl.err.missingRow", { key }) });
      } else if (!ex.editable) {
        errors.push({ key, field: "case", message: t("tbl.err.readOnlyCell") });
      }
    }

    // Build final row list for editable cases.
    interface ParsedRow {
      origKey: string;
      origCaseId: Id | null;
      caseId: Id;
      pattern: Id;
      scale: number;
    }
    const finalRows: ParsedRow[] = [];
    const setByKey = new Map(change.set.map((s) => [s.key, s.values]));

    for (const [key, ex] of existingRows) {
      if (removedSet.has(key)) continue;
      const patch = setByKey.get(key);
      if (!ex.editable) {
        if (patch) {
          errors.push({ key, field: "case", message: t("tbl.err.readOnlyCell") });
        }
        continue;
      }
      const merged = patch ? mergeRowValues(ex.values, patch) : ex.values;
      const start = errors.length;
      const caseId = reqText(merged.case, key, "case", errors);
      const pattern = reqText(merged.pattern, key, "pattern", errors);
      const scale = reqNum(merged.scale, key, "scale", errors);
      if (errors.length > start || !caseId || !pattern || scale === null) continue;
      const targetExisting = caseById.get(caseId);
      if (targetExisting && !isEditableLinearStaticCase(targetExisting)) {
        errors.push({ key, field: "case", message: t("tbl.err.readOnlyCell") });
        continue;
      }
      if (!patIds.has(pattern)) {
        errors.push({ key, field: "pattern", message: t("tbl.err.unknownRef", { id: pattern }) });
        continue;
      }
      finalRows.push({ origKey: key, origCaseId: ex.caseId, caseId, pattern, scale });
    }

    // Also catch `set` entries whose key didn't exist.
    for (const item of change.set) {
      if (!removedSet.has(item.key) && !existingRows.has(item.key)) {
        errors.push({ key: item.key, field: "case", message: t("tbl.err.missingRow", { key: item.key }) });
      }
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const v = change.add[i];
      const start = errors.length;
      const caseId = reqText(v.case, addKey, "case", errors);
      const pattern = reqText(v.pattern, addKey, "pattern", errors);
      const scale = reqNum(v.scale, addKey, "scale", errors);
      if (errors.length > start || !caseId || !pattern || scale === null) continue;
      const targetExisting = caseById.get(caseId);
      if (targetExisting && !isEditableLinearStaticCase(targetExisting)) {
        errors.push({ key: addKey, field: "case", message: t("tbl.err.readOnlyCell") });
        continue;
      }
      if (!patIds.has(pattern)) {
        errors.push({ key: addKey, field: "pattern", message: t("tbl.err.unknownRef", { id: pattern }) });
        continue;
      }
      finalRows.push({ origKey: addKey, origCaseId: null, caseId, pattern, scale });
    }

    if (errors.length > 0) return;

    // Group final rows by target caseId.
    const byTarget = new Map<Id, ParsedRow[]>();
    for (const r of finalRows) {
      const list = byTarget.get(r.caseId) ?? [];
      list.push(r);
      byTarget.set(r.caseId, list);
    }

    const origEditableIds = draft.load_cases.filter(isEditableLinearStaticCase).map((c) => c.id);
    const remainingTargets = new Set<Id>(byTarget.keys());

    // Detect clean renames: an original editable case whose rows all moved to a single brand-new caseId.
    const renamedFrom = new Map<Id, Id>(); // newId -> oldId
    const renamedOldIds = new Set<Id>();
    for (const oldId of origEditableIds) {
      if (remainingTargets.has(oldId)) continue;
      const moved = finalRows.filter((r) => r.origCaseId === oldId);
      if (moved.length > 0) {
        const dests = new Set(moved.map((r) => r.caseId));
        if (dests.size === 1) {
          const dest = moved[0].caseId;
          if (!caseById.has(dest) && !renamedFrom.has(dest)) {
            renamedFrom.set(dest, oldId);
            renamedOldIds.add(oldId);
          }
        }
      }
    }

    // Apply updates & additions via setLoadCase.
    for (const [targetId, rows] of byTarget) {
      const oldId = renamedFrom.get(targetId) ?? (caseById.has(targetId) ? targetId : null);
      const loads = rows.map((r) => ({ pattern: r.pattern, scale: r.scale }));
      try {
        const next = setLoadCase(draft, oldId, { id: targetId, loads });
        Object.assign(draft, next);
      } catch (e) {
        if (e instanceof EditError) {
          errors.push({ key: rows[0].origKey, field: "case", message: editErrorText(e) });
        } else {
          throw e;
        }
      }
    }

    // Delete editable cases that now have zero rows (and weren't renamed).
    for (const oldId of origEditableIds) {
      if (remainingTargets.has(oldId) || renamedOldIds.has(oldId)) continue;
      try {
        const next = deleteLoadCase(draft, oldId);
        Object.assign(draft, next);
      } catch (e) {
        if (e instanceof EditError) {
          errors.push({ key: `${oldId}\x000`, field: "case", message: editErrorText(e) });
        } else {
          throw e;
        }
      }
    }
  },
};
