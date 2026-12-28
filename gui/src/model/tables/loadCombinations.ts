// Editable table definition for Load Combinations: type, part, factor per row (STEP 20).

import { t } from "./helpers";
import { deleteCombination, upsertCombination } from "../ops/cases";
import { EditError } from "../ops/shared";
import { COMBO_TYPES, type ComboItem, type ComboType, type Id, type LoadCombination, type Model } from "../types";
import { editErrorText, mergeRowValues, reqNum, reqText, reqWord } from "./helpers";
import type { ColumnDef, RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

function comboRowKey(comboId: Id, index: number): string {
  return `${comboId}\x00${index}`;
}

function isCaseId(model: Model, id: Id): boolean {
  return (
    model.load_cases.some((c) => c.id === id) ||
    (model.spectrum_cases ?? []).some((s) => s.id === id) ||
    (model.history_cases ?? []).some((h) => h.id === id)
  );
}

function partChoices(model: Model): string[] {
  return [
    ...model.load_cases.map((c) => c.id),
    ...(model.spectrum_cases ?? []).map((s) => s.id),
    ...(model.history_cases ?? []).map((h) => h.id),
    ...model.load_combinations.map((c) => c.id),
  ];
}

const COLUMNS: readonly ColumnDef[] = [
  { field: "id", label: "col.combo", kind: "text", required: true },
  { field: "type", label: "col.type", kind: "words", required: true, choices: COMBO_TYPES },
  { field: "part", label: "col.part", kind: "names", required: true, choices: partChoices },
  { field: "scale", label: "df.comboScale", kind: "number", required: true },
];

function buildRows(model: Model): TableRow[] {
  const out: TableRow[] = [];
  for (const c of model.load_combinations) {
    if (c.items.length === 0) {
      out.push({
        key: comboRowKey(c.id, 0),
        values: { id: c.id, type: c.type, part: "", scale: 1 },
      });
    } else {
      c.items.forEach((it, idx) => {
        out.push({
          key: comboRowKey(c.id, idx),
          values: { id: c.id, type: c.type, part: it.case ?? it.combo ?? "", scale: it.scale },
        });
      });
    }
  }
  return out;
}

interface ParsedComboRow {
  rowKey: string;
  origComboId: Id | null;
  id: Id;
  type: ComboType;
  part: Id;
  scale: number;
}

export const loadCombinationsTableDef: TableDef = {
  id: "loadCombinations",
  columns: COLUMNS,
  rows: buildRows,
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const currentRows = buildRows(draft);
    const byKey = new Map(currentRows.map((r) => [r.key, r]));
    const origComboByKey = new Map<string, Id>();
    for (const c of draft.load_combinations) {
      const count = Math.max(1, c.items.length);
      for (let i = 0; i < count; i++) origComboByKey.set(comboRowKey(c.id, i), c.id);
    }

    const removedKeys = new Set(change.remove);
    for (const key of change.remove) {
      if (!byKey.has(key)) {
        errors.push({ key, field: "id", message: t("tbl.err.unknownRef", { id: key }) });
      }
    }
    const updateByKey = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byKey.has(u.key)) {
        errors.push({ key: u.key, field: "id", message: t("tbl.err.unknownRef", { id: u.key }) });
        continue;
      }
      if (!removedKeys.has(u.key)) updateByKey.set(u.key, u.values);
    }
    if (errors.length) return;

    const surviving: ParsedComboRow[] = [];
    const parseRow = (rowKey: string, origComboId: Id | null, values: RowValues): ParsedComboRow | null => {
      const id = reqText(values.id, rowKey, "id", errors);
      const type = reqWord(values.type, COMBO_TYPES, rowKey, "type", errors);
      const part = reqText(values.part, rowKey, "part", errors);
      const scale = reqNum(values.scale, rowKey, "scale", errors);
      if (id === null || type === null || part === null || scale === null) return null;
      return { rowKey, origComboId, id, type, part, scale };
    };

    for (const r of currentRows) {
      if (removedKeys.has(r.key)) continue;
      const merged = updateByKey.has(r.key) ? mergeRowValues(r.values, updateByKey.get(r.key)!) : r.values;
      const parsed = parseRow(r.key, origComboByKey.get(r.key) ?? null, merged);
      if (parsed) surviving.push(parsed);
    }
    change.add.forEach((values, i) => {
      const parsed = parseRow(`add:${i}`, null, values);
      if (parsed) surviving.push(parsed);
    });
    if (errors.length) return;

    const origToNewIds = new Map<Id, Set<Id>>();
    for (const r of surviving) {
      if (r.origComboId !== null) {
        let s = origToNewIds.get(r.origComboId);
        if (!s) {
          s = new Set();
          origToNewIds.set(r.origComboId, s);
        }
        s.add(r.id);
      }
    }
    const renameMap = new Map<Id, Id>();
    const reverseRename = new Map<Id, Id>();
    for (const [oldId, newIds] of origToNewIds) {
      if (newIds.size === 1) {
        const [newId] = [...newIds];
        if (newId !== oldId && !reverseRename.has(newId)) {
          renameMap.set(oldId, newId);
          reverseRename.set(newId, oldId);
        }
      }
    }

    const groups = new Map<Id, ParsedComboRow[]>();
    for (const r of surviving) {
      let list = groups.get(r.id);
      if (!list) {
        list = [];
        groups.set(r.id, list);
      }
      list.push(r);
    }

    const finalComboIds = new Set(groups.keys());
    for (const [, list] of groups) {
      const firstType = list[0].type;
      for (const r of list) {
        if (r.type !== firstType) {
          errors.push({ key: r.rowKey, field: "type", message: t("tbl.err.comboTypes", { id: r.id }) });
        }
        const effectivePart = renameMap.get(r.part) ?? r.part;
        if (!isCaseId(draft, r.part) && !finalComboIds.has(r.part) && !finalComboIds.has(effectivePart)) {
          errors.push({ key: r.rowKey, field: "part", message: editErrorText(new EditError("err.comboUnknownPart", { id: r.part })) });
        }
      }
    }
    if (errors.length) return;

    const existingById = new Map(draft.load_combinations.map((c) => [c.id, c]));
    let working: Model = draft;

    // 1. Apply renames first (two-pass via temp ids to allow swaps).
    const tempNames = new Map<Id, Id>();
    let tmpSeq = 0;
    for (const [oldId, newId] of renameMap) {
      if (oldId === newId) continue;
      let tmp = `__tmp_combo_${tmpSeq++}__`;
      while (working.load_combinations.some((c) => c.id === tmp)) tmp = `__tmp_combo_${tmpSeq++}__`;
      const cur = working.load_combinations.find((c) => c.id === oldId);
      if (!cur) continue;
      try {
        working = upsertCombination(working, oldId, { ...cur, id: tmp });
        tempNames.set(oldId, tmp);
      } catch (e) {
        errors.push({ key: comboRowKey(oldId, 0), field: "id", message: editErrorText(e) });
        return;
      }
    }
    for (const [oldId, tmp] of tempNames) {
      const newId = renameMap.get(oldId)!;
      const cur = working.load_combinations.find((c) => c.id === tmp);
      if (!cur) continue;
      try {
        working = upsertCombination(working, tmp, { ...cur, id: newId });
      } catch (e) {
        const firstRow = groups.get(newId)?.[0]?.rowKey ?? comboRowKey(oldId, 0);
        errors.push({ key: firstRow, field: "id", message: editErrorText(e) });
        return;
      }
    }

    // 2. Delete combos that have no surviving rows (retry loop for nested combo deletions).
    const toDelete = working.load_combinations.map((c) => c.id).filter((id) => !finalComboIds.has(id));
    let pendingDelete = [...toDelete];
    while (pendingDelete.length > 0) {
      const nextPending: Id[] = [];
      let progressed = false;
      let lastErr: { id: Id; err: unknown } | null = null;
      for (const id of pendingDelete) {
        try {
          working = deleteCombination(working, id);
          progressed = true;
        } catch (e) {
          nextPending.push(id);
          lastErr = { id, err: e };
        }
      }
      if (!progressed && lastErr) {
        errors.push({ key: comboRowKey(lastErr.id, 0), field: "id", message: editErrorText(lastErr.err) });
        return;
      }
      pendingDelete = nextPending;
    }

    // 3. Upsert all surviving/new combinations (retry loop so combos referencing newly added combos succeed).
    const buildCombo = (id: Id, list: ParsedComboRow[]): LoadCombination => {
      const prev = existingById.get(reverseRename.get(id) ?? id);
      const type = list[0].type;
      const items: ComboItem[] = list.map((r) => {
        if (isCaseId(working, r.part)) return { case: r.part, scale: r.scale };
        const targetPart = renameMap.get(r.part) ?? r.part;
        return { combo: targetPart, scale: r.scale };
      });
      const of = type === "mean" ? (prev?.of ?? "peaks") : undefined;
      return { id, type, items, ...(of !== undefined ? { of } : {}) };
    };

    let pendingUpsert = [...groups.entries()];
    while (pendingUpsert.length > 0) {
      const nextPending: [Id, ParsedComboRow[]][] = [];
      let progressed = false;
      let lastErr: { list: ParsedComboRow[]; err: unknown } | null = null;
      for (const [id, list] of pendingUpsert) {
        const combo = buildCombo(id, list);
        const exists = working.load_combinations.some((c) => c.id === id);
        try {
          working = upsertCombination(working, exists ? id : null, combo);
          progressed = true;
        } catch (e) {
          nextPending.push([id, list]);
          lastErr = { list, err: e };
        }
      }
      if (!progressed && lastErr) {
        errors.push({ key: lastErr.list[0].rowKey, field: "id", message: editErrorText(lastErr.err) });
        return;
      }
      pendingUpsert = nextPending;
    }

    // All of it: a renamed combination is renamed wherever the model names it.
    Object.assign(draft, working);
  },
};
