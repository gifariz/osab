// Editable table definition for Materials.

import { t } from "./helpers";
import { materialType } from "../materials";
import { deleteMaterialInPlace, upsertMaterialInPlace } from "../ops/props";
import { EditError } from "../ops/shared";
import type { Material, MaterialType, Model } from "../types";
import { buildRenamePasses, editErrorText, mergeRowValues, optNum, reqNum, reqText, reqWord } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

const MAT_TYPES: readonly MaterialType[] = ["steel", "concrete", "other"];

function mapMaterialErrorField(err: unknown, mat?: Partial<Material>): string {
  if (!(err instanceof EditError)) return "";
  switch (err.key) {
    case "err.EPositive": return "E";
    case "err.GorNu": return "G";
    case "err.weightNegative": return "weight";
    case "err.strengthPositive":
      if (mat?.fc !== undefined && !(mat.fc > 0)) return "fc";
      if (mat?.fu !== undefined && !(mat.fu > 0)) return "fu";
      return "fy";
    case "err.giveName":
    case "err.nameExists":
    case "err.materialUsed":
    case "err.materialUsedAreas":
      return "name";
    default:
      return "";
  }
}

function rowFromMaterial(m: Material): TableRow {
  const type = materialType(m);
  return {
    key: m.id,
    values: {
      name: m.id,
      type,
      E: m.E,
      nu: m.nu,
      G: m.G,
      weight: m.weight,
      fy: m.fy,
      fu: m.fu,
      fc: m.fc,
    },
  };
}

function parseMaterialValues(values: RowValues, key: string, errors: TableError[]): Material | null {
  const startErrs = errors.length;
  const id = reqText(values.name, key, "name", errors);
  const type = reqWord(values.type ?? "other", MAT_TYPES, key, "type", errors);
  const E = reqNum(values.E, key, "E", errors);
  const nu = optNum(values.nu, key, "nu", errors);
  const G = optNum(values.G, key, "G", errors);
  const weight = optNum(values.weight, key, "weight", errors);
  const fy = optNum(values.fy, key, "fy", errors);
  const fu = optNum(values.fu, key, "fu", errors);
  const fc = optNum(values.fc, key, "fc", errors);
  if (errors.length > startErrs || id === null || type === null || E === null) return null;
  const mat: Material = { id, type, E };
  if (nu !== undefined && nu !== null) mat.nu = nu;
  if (G !== undefined && G !== null) mat.G = G;
  if (weight !== undefined && weight !== null) mat.weight = weight;
  if (fy !== undefined && fy !== null) mat.fy = fy;
  if (fu !== undefined && fu !== null) mat.fu = fu;
  if (fc !== undefined && fc !== null) mat.fc = fc;
  return mat;
}

export const materialsTableDef: TableDef = {
  id: "materials",
  keyField: "name",
  columns: [
    { field: "name", label: "col.material", kind: "text", required: true },
    { field: "type", label: "col.type", kind: "words", choices: MAT_TYPES, required: true },
    { field: "E", label: "col.E", kind: "number", quantity: "modulus", required: true },
    { field: "nu", label: "col.nu", kind: "number" },
    { field: "G", label: "col.G", kind: "number", quantity: "modulus" },
    { field: "weight", label: "col.unitWeight", kind: "number", quantity: "weightPerVolume" },
    { field: "fy", label: "col.fy", kind: "number", quantity: "stress" },
    { field: "fu", label: "col.fu", kind: "number", quantity: "stress" },
    { field: "fc", label: "col.fc", kind: "number", quantity: "stress" },
  ],
  rows: (model: Model) => model.materials.map(rowFromMaterial),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    // 1. Parse all `set` items against current model rows, and collect renames.
    const parsedSets: { key: string; mat: Material }[] = [];
    const renames: { key: string; to: string }[] = [];
    const existingById = new Map(draft.materials.map((m) => [m.id, m]));

    for (const item of change.set) {
      const orig = existingById.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromMaterial(orig).values, item.values);
      const mat = parseMaterialValues(merged, item.key, errors);
      if (!mat) continue;
      parsedSets.push({ key: item.key, mat });
      if (mat.id !== item.key) renames.push({ key: item.key, to: mat.id });
    }

    // 2. Stage renames with two-phase temp IDs so swaps (A <-> B) succeed.
    const { phase1, phase2 } = buildRenamePasses(
      draft.materials.map((m) => m.id),
      renames,
    );
    const currentKey = new Map<string, string>();
    for (const m of draft.materials) currentKey.set(m.id, m.id);

    for (const step of phase1) {
      const m = draft.materials.find((x) => x.id === step.from);
      if (!m) continue;
      try {
        upsertMaterialInPlace(draft, step.from, { ...m, id: step.to });
        currentKey.set(step.origKey, step.to);
      } catch (err) {
        errors.push({ key: step.origKey, field: mapMaterialErrorField(err, m), message: editErrorText(err) });
      }
    }

    // Apply value updates (keeping temporary key if phase2 will finalize rename).
    const phase2Map = new Map(phase2.map((p) => [p.origKey, p]));
    for (const { key, mat } of parsedSets) {
      const curId = currentKey.get(key) ?? key;
      const p2 = phase2Map.get(key);
      const targetId = p2 ? p2.to : mat.id;
      try {
        upsertMaterialInPlace(draft, curId, { ...mat, id: targetId });
        currentKey.set(key, targetId);
      } catch (err) {
        errors.push({ key, field: mapMaterialErrorField(err, mat), message: editErrorText(err) });
      }
    }

    // 3. Apply additions.
    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const mat = parseMaterialValues(change.add[i], addKey, errors);
      if (!mat) continue;
      try {
        upsertMaterialInPlace(draft, null, mat);
      } catch (err) {
        errors.push({ key: addKey, field: mapMaterialErrorField(err, mat), message: editErrorText(err) });
      }
    }

    // 4. Apply deletions last.
    for (const id of change.remove) {
      if (!draft.materials.some((m) => m.id === id)) {
        errors.push({ key: id, field: "name", message: t("tbl.err.missingRow", { key: id }) });
        continue;
      }
      try {
        deleteMaterialInPlace(draft, id);
      } catch (err) {
        errors.push({ key: id, field: mapMaterialErrorField(err), message: editErrorText(err) });
      }
    }
  },
};
