// Editable table definition for Load Patterns (name, type, self-weight) (STEP 16).

import { t } from "./helpers";
import { deleteLoadPatternInPlace, upsertLoadPatternInPlace, type PatternSpec } from "../ops/cases";
import { EditError } from "../ops/shared";
import { PATTERN_TYPES, type Id, type LoadPattern, type Model, type PatternType } from "../types";
import { editErrorText, mergeRowValues, optNum, reqWord, reqText } from "./helpers";
import type { TableChange, TableDef, TableError, TableRow } from "./types";

function rowFromPattern(p: LoadPattern): TableRow {
  return {
    key: p.id,
    values: {
      name: p.id,
      type: p.type,
      selfWeight: p.self_weight ?? 0,
    },
  };
}

export const loadPatternsTableDef: TableDef = {
  id: "loadPatterns",
  keyField: "name",
  columns: [
    { field: "name", label: "col.loadPattern", kind: "text", required: true },
    { field: "type", label: "col.type", kind: "words", required: true, choices: PATTERN_TYPES },
    { field: "selfWeight", label: "col.selfWeight", kind: "number" },
  ],
  rows: (model: Model) => model.load_patterns.map(rowFromPattern),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const byId = new Map<Id, LoadPattern>(draft.load_patterns.map((p) => [p.id, p]));
    const parsedSets: Array<{ key: Id; spec: PatternSpec }> = [];
    const parsedAdds: Array<{ key: string; spec: PatternSpec }> = [];

    for (const item of change.set) {
      const orig = byId.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromPattern(orig).values, item.values);
      const start = errors.length;
      const id = reqText(merged.name, item.key, "name", errors);
      const type = reqWord(merged.type, PATTERN_TYPES, item.key, "type", errors) as PatternType | null;
      const sw = optNum(merged.selfWeight, item.key, "selfWeight", errors) ?? 0;
      if (errors.length === start && id && type) {
        parsedSets.push({ key: item.key, spec: { id, type, self_weight: sw } });
      }
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const v = change.add[i];
      const start = errors.length;
      const id = reqText(v.name, addKey, "name", errors);
      const type = reqWord(v.type, PATTERN_TYPES, addKey, "type", errors) as PatternType | null;
      const sw = optNum(v.selfWeight, addKey, "selfWeight", errors) ?? 0;
      if (errors.length === start && id && type) {
        parsedAdds.push({ key: addKey, spec: { id, type, self_weight: sw } });
      }
    }

    if (errors.length > 0) return;

    // Two-pass rename so swapping two pattern names works without colliding.
    const renames = parsedSets.filter((s) => s.spec.id !== s.key);
    const tempIds = new Map<Id, Id>();
    let tmpCounter = 0;
    const allIds = new Set<Id>(draft.load_patterns.map((p) => p.id));
    for (const r of renames) {
      let tmp = `__tmp_pat_${tmpCounter++}`;
      while (allIds.has(tmp)) tmp = `__tmp_pat_${tmpCounter++}`;
      allIds.add(tmp);
      tempIds.set(r.key, tmp);
      const orig = draft.load_patterns.find((p) => p.id === r.key);
      if (!orig) continue;
      try {
        upsertLoadPatternInPlace(draft, r.key, { id: tmp, type: orig.type, self_weight: orig.self_weight ?? 0 });
      } catch (e) {
        if (e instanceof EditError) errors.push({ key: r.key, field: "name", message: editErrorText(e) });
        else throw e;
      }
    }
    if (errors.length > 0) return;

    for (const s of parsedSets) {
      const curId = tempIds.get(s.key) ?? s.key;
      try {
        upsertLoadPatternInPlace(draft, curId, s.spec);
      } catch (e) {
        if (e instanceof EditError) errors.push({ key: s.key, field: "name", message: editErrorText(e) });
        else throw e;
      }
    }

    for (const a of parsedAdds) {
      try {
        upsertLoadPatternInPlace(draft, null, a.spec);
      } catch (e) {
        if (e instanceof EditError) errors.push({ key: a.key, field: "name", message: editErrorText(e) });
        else throw e;
      }
    }

    for (const key of change.remove) {
      if (!draft.load_patterns.some((p) => p.id === key)) {
        errors.push({ key, field: "name", message: t("tbl.err.missingRow", { key }) });
        continue;
      }
      try {
        deleteLoadPatternInPlace(draft, key);
      } catch (e) {
        if (e instanceof EditError) errors.push({ key, field: "name", message: editErrorText(e) });
        else throw e;
      }
    }
  },
};
