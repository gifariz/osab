// Editable table definition for Frame Sections (General sections editable; shaped/nonprismatic numbers read-only).

import { t } from "./helpers";
import { SHAPES, sectionShape } from "../sectionShapes";
import { deleteSectionInPlace, upsertSectionInPlace } from "../ops/props";
import { EditError } from "../ops/shared";
import type { Model, Section } from "../types";
import { buildRenamePasses, editErrorText, mergeRowValues, optNum, reqNum, reqText } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

const NUMERIC_FIELDS = ["A", "I33", "I22", "I23", "J", "As2", "As3", "depth", "width"] as const;

function isShapedOrNonprismatic(model: Model, sec: Section | undefined): boolean {
  if (!sec) return false;
  if (sec.nonprismatic) return true;
  return sectionShape(model, sec) !== undefined;
}

function shapeLabel(model: Model, s: Section): string {
  if (s.nonprismatic) return t("df.shapeNonprismatic");
  const shape = sectionShape(model, s);
  if (!shape) return t("df.shapeGeneral");
  return shape.type === "aisc" ? `AISC ${shape.name ?? ""}`.trim() : t(SHAPES[shape.type].label);
}

function rowFromSection(model: Model, s: Section): TableRow {
  if (s.nonprismatic) {
    return {
      key: s.id,
      values: {
        name: s.id,
        shape: shapeLabel(model, s),
      },
    };
  }
  return {
    key: s.id,
    values: {
      name: s.id,
      shape: shapeLabel(model, s),
      A: s.A,
      I33: s.I33,
      I22: s.I22,
      I23: s.I23 ?? 0,
      J: s.J,
      As2: s.As2 ?? 0,
      As3: s.As3 ?? 0,
      depth: s.depth,
      width: s.width,
    },
  };
}

function mapSectionErrorField(err: unknown): string {
  if (!(err instanceof EditError)) return "";
  switch (err.key) {
    case "err.propPositive": return String(err.params?.prop ?? "A");
    case "err.shearNegative": return "As2";
    case "err.referredI23": return "I23";
    case "err.giveName":
    case "err.nameExists":
    case "err.sectionUsed":
    case "err.sectionInNonprismatic":
    case "err.sectionInStage":
      return "name";
    default:
      return "";
  }
}

function parseGeneralSection(values: RowValues, key: string, base: Section | undefined, errors: TableError[]): Section | null {
  const start = errors.length;
  const id = reqText(values.name, key, "name", errors);
  const A = reqNum(values.A, key, "A", errors);
  const I33 = reqNum(values.I33, key, "I33", errors);
  const I22 = reqNum(values.I22, key, "I22", errors);
  const I23 = optNum(values.I23, key, "I23", errors);
  const J = reqNum(values.J, key, "J", errors);
  const As2 = optNum(values.As2, key, "As2", errors);
  const As3 = optNum(values.As3, key, "As3", errors);
  const depth = optNum(values.depth, key, "depth", errors);
  const width = optNum(values.width, key, "width", errors);
  if (errors.length > start || id === null || A === null || I33 === null || I22 === null || J === null) return null;
  const sec: Section = { ...(base ?? {}), id, A, I33, I22, J };
  if (I23 !== undefined && I23 !== null && I23 !== 0) sec.I23 = I23;
  else delete sec.I23;
  if (As2 !== undefined && As2 !== null && As2 !== 0) sec.As2 = As2;
  else delete sec.As2;
  if (As3 !== undefined && As3 !== null && As3 !== 0) sec.As3 = As3;
  else delete sec.As3;
  if (depth !== undefined && depth !== null) sec.depth = depth;
  else delete sec.depth;
  if (width !== undefined && width !== null) sec.width = width;
  else delete sec.width;
  return sec;
}

const numReadOnly = (row: TableRow, model: Model): boolean => {
  const sec = model.sections.find((s) => s.id === row.key);
  return isShapedOrNonprismatic(model, sec);
};

export const frameSectionsTableDef: TableDef = {
  id: "frameSections",
  keyField: "name",
  columns: [
    { field: "name", label: "col.section", kind: "text", required: true },
    { field: "shape", label: "col.shape", kind: "text", readOnly: true },
    { field: "A", label: "A", kind: "number", quantity: "sectionArea", required: true, readOnly: numReadOnly },
    { field: "I33", label: "I33", kind: "number", quantity: "length4", required: true, readOnly: numReadOnly },
    { field: "I22", label: "I22", kind: "number", quantity: "length4", required: true, readOnly: numReadOnly },
    { field: "I23", label: "I23", kind: "number", quantity: "length4", readOnly: numReadOnly },
    { field: "J", label: "J", kind: "number", quantity: "length4", required: true, readOnly: numReadOnly },
    { field: "As2", label: "As2", kind: "number", quantity: "sectionArea", readOnly: numReadOnly },
    { field: "As3", label: "As3", kind: "number", quantity: "sectionArea", readOnly: numReadOnly },
    { field: "depth", label: "col.depth", kind: "number", quantity: "sectionLength", readOnly: numReadOnly },
    { field: "width", label: "col.width", kind: "number", quantity: "sectionLength", readOnly: numReadOnly },
  ],
  rows: (model: Model) => model.sections.map((s) => rowFromSection(model, s)),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const existingById = new Map(draft.sections.map((s) => [s.id, s]));
    const parsedSets: { key: string; sec: Section; preserveShape: boolean }[] = [];
    const renames: { key: string; to: string }[] = [];

    for (const item of change.set) {
      const orig = existingById.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const locked = isShapedOrNonprismatic(draft, orig);
      if (locked) {
        let badLocked = false;
        for (const f of NUMERIC_FIELDS) {
          if (f in item.values) {
            errors.push({ key: item.key, field: f, message: t("tbl.err.readOnlyCell") });
            badLocked = true;
          }
        }
        if (badLocked) continue;
        const newId = "name" in item.values ? reqText(item.values.name, item.key, "name", errors) : orig.id;
        if (newId === null) continue;
        parsedSets.push({ key: item.key, sec: { ...orig, id: newId }, preserveShape: true });
        if (newId !== item.key) renames.push({ key: item.key, to: newId });
      } else {
        const merged = mergeRowValues(rowFromSection(draft, orig).values, item.values);
        const sec = parseGeneralSection(merged, item.key, orig, errors);
        if (!sec) continue;
        parsedSets.push({ key: item.key, sec, preserveShape: false });
        if (sec.id !== item.key) renames.push({ key: item.key, to: sec.id });
      }
    }

    const { phase1, phase2 } = buildRenamePasses(
      draft.sections.map((s) => s.id),
      renames,
    );
    const currentKey = new Map<string, string>();
    for (const s of draft.sections) currentKey.set(s.id, s.id);

    for (const step of phase1) {
      const s = draft.sections.find((x) => x.id === step.from);
      if (!s) continue;
      try {
        upsertSectionInPlace(draft, step.from, { ...s, id: step.to }, undefined);
        currentKey.set(step.origKey, step.to);
      } catch (err) {
        errors.push({ key: step.origKey, field: mapSectionErrorField(err), message: editErrorText(err) });
      }
    }

    const phase2Map = new Map(phase2.map((p) => [p.origKey, p]));
    for (const { key, sec, preserveShape } of parsedSets) {
      const curId = currentKey.get(key) ?? key;
      const p2 = phase2Map.get(key);
      const targetId = p2 ? p2.to : sec.id;
      try {
        upsertSectionInPlace(draft, curId, { ...sec, id: targetId }, preserveShape ? undefined : null);
        currentKey.set(key, targetId);
      } catch (err) {
        errors.push({ key, field: mapSectionErrorField(err), message: editErrorText(err) });
      }
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const sec = parseGeneralSection(change.add[i], addKey, undefined, errors);
      if (!sec) continue;
      try {
        upsertSectionInPlace(draft, null, sec, null);
      } catch (err) {
        errors.push({ key: addKey, field: mapSectionErrorField(err), message: editErrorText(err) });
      }
    }

    for (const id of change.remove) {
      if (!draft.sections.some((s) => s.id === id)) {
        errors.push({ key: id, field: "name", message: t("tbl.err.missingRow", { key: id }) });
        continue;
      }
      try {
        deleteSectionInPlace(draft, id);
      } catch (err) {
        errors.push({ key: id, field: mapSectionErrorField(err), message: editErrorText(err) });
      }
    }
  },
};
