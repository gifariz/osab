// Editable table definitions for Joint Restraints and Joint Springs (STEP 15).

import { t } from "./helpers";
import { checkBodyRestraints, EditError } from "../ops/shared";
import { setRestraintsInPlace, setSpringsInPlace, springsOf } from "../ops/supports";
import { DOFS, type Fix, type Id, type Model, type Spring, type Support } from "../types";
import { editErrorText, mergeRowValues, optNum, reqText } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

export function flagsFromFix(fix: Fix): boolean[] {
  if (fix === "fixed") return [true, true, true, true, true, true];
  if (fix === "pinned") return [true, true, true, false, false, false];
  return DOFS.map((d) => fix.includes(d));
}

function rowFromSupport(s: Support): TableRow {
  const flags = flagsFromFix(s.fix);
  const values: RowValues = { node: s.node };
  DOFS.forEach((d, i) => {
    values[d] = flags[i];
  });
  return { key: s.node, values };
}

function readBool(v: unknown): boolean {
  if (typeof v === "boolean") return v;
  if (typeof v === "number") return v !== 0;
  if (typeof v === "string") {
    const s = v.trim().toLowerCase();
    return s === "true" || s === "1" || s === "x" || s === "✓" || s === "yes" || s === "ya";
  }
  return false;
}

export const restraintsTableDef: TableDef = {
  id: "restraints",
  keyField: "node",
  columns: [
    { field: "node", label: "col.joint", kind: "names", required: true, choices: (m) => m.nodes.map((n) => n.id) },
    { field: "ux", label: "UX", kind: "bool" },
    { field: "uy", label: "UY", kind: "bool" },
    { field: "uz", label: "UZ", kind: "bool" },
    { field: "rx", label: "RX", kind: "bool" },
    { field: "ry", label: "RY", kind: "bool" },
    { field: "rz", label: "RZ", kind: "bool" },
  ],
  rows: (model: Model) => model.supports.map(rowFromSupport),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const nodeIds = new Set<Id>(draft.nodes.map((n) => n.id));
    const byNode = new Map<Id, Support>(draft.supports.map((s) => [s.node, s]));
    const removedSet = new Set<Id>(change.remove);
    const seenTargets = new Set<Id>();

    // Track untouched existing rows so duplicates against them are caught.
    const touchedKeys = new Set<Id>([...change.set.map((s) => s.key), ...change.remove]);
    for (const s of draft.supports) {
      if (!touchedKeys.has(s.node)) seenTargets.add(s.node);
    }

    const toClear: Id[] = [];
    const toSet: Array<{ key: string; node: Id; flags: boolean[] }> = [];

    for (const key of change.remove) {
      if (!byNode.has(key)) {
        errors.push({ key, field: "node", message: t("tbl.err.missingRow", { key }) });
      } else {
        toClear.push(key);
      }
    }

    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const orig = byNode.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromSupport(orig).values, item.values);
      const start = errors.length;
      const node = reqText(merged.node, item.key, "node", errors);
      if (!node || errors.length > start) continue;
      if (!nodeIds.has(node)) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.unknownRef", { id: node }) });
        continue;
      }
      if (seenTargets.has(node)) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.duplicateRow", { id: node }) });
        continue;
      }
      seenTargets.add(node);
      if (node !== item.key) toClear.push(item.key);
      toSet.push({ key: item.key, node, flags: DOFS.map((d) => readBool(merged[d])) });
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const v = change.add[i];
      const start = errors.length;
      const node = reqText(v.node, addKey, "node", errors);
      if (!node || errors.length > start) continue;
      if (!nodeIds.has(node)) {
        errors.push({ key: addKey, field: "node", message: t("tbl.err.unknownRef", { id: node }) });
        continue;
      }
      if (seenTargets.has(node)) {
        errors.push({ key: addKey, field: "node", message: t("tbl.err.duplicateRow", { id: node }) });
        continue;
      }
      seenTargets.add(node);
      toSet.push({ key: addKey, node, flags: DOFS.map((d) => readBool(v[d])) });
    }

    if (errors.length > 0) return;

    if (toClear.length > 0) {
      setRestraintsInPlace(draft, toClear, [false, false, false, false, false, false], false);
    }
    for (const op of toSet) {
      setRestraintsInPlace(draft, [op.node], op.flags, false);
    }
    try {
      checkBodyRestraints(draft);
    } catch (e) {
      if (e instanceof EditError) {
        errors.push({ key: toSet[0]?.key ?? "", field: "node", message: editErrorText(e) });
      } else {
        throw e;
      }
    }
  },
};

function rowFromSpring(model: Model, s: Spring): TableRow {
  const vals = springsOf(model, s.node);
  const values: RowValues = { node: s.node };
  DOFS.forEach((d, i) => {
    values[d] = vals[i];
  });
  return { key: s.node, values };
}

export const springsTableDef: TableDef = {
  id: "springs",
  keyField: "node",
  columns: [
    { field: "node", label: "col.joint", kind: "names", required: true, choices: (m) => m.nodes.map((n) => n.id) },
    { field: "ux", label: "UX", kind: "number", quantity: "transStiffness" },
    { field: "uy", label: "UY", kind: "number", quantity: "transStiffness" },
    { field: "uz", label: "UZ", kind: "number", quantity: "transStiffness" },
    { field: "rx", label: "RX", kind: "number", quantity: "rotStiffness" },
    { field: "ry", label: "RY", kind: "number", quantity: "rotStiffness" },
    { field: "rz", label: "RZ", kind: "number", quantity: "rotStiffness" },
  ],
  rows: (model: Model) => model.springs.map((s) => rowFromSpring(model, s)),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const nodeIds = new Set<Id>(draft.nodes.map((n) => n.id));
    const byNode = new Map<Id, Spring>(draft.springs.map((s) => [s.node, s]));
    const removedSet = new Set<Id>(change.remove);
    const seenTargets = new Set<Id>();

    const touchedKeys = new Set<Id>([...change.set.map((s) => s.key), ...change.remove]);
    for (const s of draft.springs) {
      if (!touchedKeys.has(s.node)) seenTargets.add(s.node);
    }

    const toClear: Id[] = [];
    const toSet: Array<{ key: string; node: Id; vals: number[] }> = [];

    for (const key of change.remove) {
      if (!byNode.has(key)) {
        errors.push({ key, field: "node", message: t("tbl.err.missingRow", { key }) });
      } else {
        toClear.push(key);
      }
    }

    const readStiffnesses = (raw: RowValues, key: string): number[] | null => {
      const start = errors.length;
      const vals = DOFS.map((d) => optNum(raw[d], key, d, errors) ?? 0);
      if (errors.length > start) return null;
      let bad = false;
      DOFS.forEach((d, i) => {
        if (vals[i] < 0) {
          errors.push({ key, field: d, message: t("err.springsNegative") });
          bad = true;
        }
      });
      return bad ? null : vals;
    };

    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const orig = byNode.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromSpring(draft, orig).values, item.values);
      const start = errors.length;
      const node = reqText(merged.node, item.key, "node", errors);
      const vals = readStiffnesses(merged, item.key);
      if (!node || errors.length > start || !vals) continue;
      if (!nodeIds.has(node)) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.unknownRef", { id: node }) });
        continue;
      }
      if (seenTargets.has(node)) {
        errors.push({ key: item.key, field: "node", message: t("tbl.err.duplicateRow", { id: node }) });
        continue;
      }
      seenTargets.add(node);
      if (node !== item.key) toClear.push(item.key);
      toSet.push({ key: item.key, node, vals });
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const v = change.add[i];
      const start = errors.length;
      const node = reqText(v.node, addKey, "node", errors);
      const vals = readStiffnesses(v, addKey);
      if (!node || errors.length > start || !vals) continue;
      if (!nodeIds.has(node)) {
        errors.push({ key: addKey, field: "node", message: t("tbl.err.unknownRef", { id: node }) });
        continue;
      }
      if (seenTargets.has(node)) {
        errors.push({ key: addKey, field: "node", message: t("tbl.err.duplicateRow", { id: node }) });
        continue;
      }
      seenTargets.add(node);
      toSet.push({ key: addKey, node, vals });
    }

    if (errors.length > 0) return;

    if (toClear.length > 0) {
      setSpringsInPlace(draft, toClear, [0, 0, 0, 0, 0, 0], "delete");
    }
    for (const op of toSet) {
      try {
        setSpringsInPlace(draft, [op.node], op.vals, "replace");
      } catch (e) {
        if (e instanceof EditError) {
          errors.push({ key: op.key, field: "node", message: editErrorText(e) });
        } else {
          throw e;
        }
      }
    }
  },
};
