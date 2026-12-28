// Editable table definition for Area Sections (decks are read-only).

import { t } from "./helpers";
import { deleteAreaSectionInPlace, upsertAreaSectionInPlace } from "../areaOps";
import { EditError } from "../ops/shared";
import type { AreaSection, Model, ShellType } from "../types";
import { buildRenamePasses, editErrorText, mergeRowValues, reqNum, reqText, reqWord } from "./helpers";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

const PROP_TYPES = ["slab", "wall"] as const;
const SHELL_TYPES: readonly ShellType[] = ["shell-thin", "shell-thick", "membrane"];

function isDeck(s: AreaSection | undefined): boolean {
  return Boolean(s && (s.property_type === "deck" || s.deck));
}

function rowFromAreaSection(s: AreaSection): TableRow {
  return {
    key: s.id,
    values: {
      name: s.id,
      property_type: s.property_type ?? "slab",
      type: s.type,
      material: s.material,
      thickness: s.thickness,
    },
  };
}

function mapAreaSectionErrorField(err: unknown): string {
  if (!(err instanceof EditError)) return "";
  switch (err.key) {
    case "err.giveName":
    case "err.nameExists":
    case "err.areaSectionUsed":
    case "err.areaSectionInStage":
      return "name";
    case "err.areaSectionMaterial":
    case "err.deckMaterial":
      return "material";
    case "err.thicknessPositive":
      return "thickness";
    default:
      return "";
  }
}

function parseAreaSection(values: RowValues, key: string, base: AreaSection | undefined, errors: TableError[]): AreaSection | null {
  const start = errors.length;
  const id = reqText(values.name, key, "name", errors);
  const property_type = reqWord(values.property_type ?? "slab", PROP_TYPES, key, "property_type", errors);
  const type = reqWord(values.type ?? "shell-thin", SHELL_TYPES, key, "type", errors);
  const material = reqText(values.material, key, "material", errors);
  const thickness = reqNum(values.thickness, key, "thickness", errors);
  if (errors.length > start || id === null || property_type === null || type === null || material === null || thickness === null) return null;
  return { ...(base ?? {}), id, property_type, type, material, thickness };
}

const deckReadOnly = (row: TableRow, model: Model): boolean =>
  isDeck(model.area_sections.find((s) => s.id === row.key));

export const areaSectionsTableDef: TableDef = {
  id: "areaSections",
  keyField: "name",
  rowReadOnly: deckReadOnly,
  columns: [
    { field: "name", label: "col.section", kind: "text", required: true, readOnly: deckReadOnly },
    { field: "property_type", label: "col.propertyType", kind: "words", choices: PROP_TYPES, required: true, readOnly: deckReadOnly },
    { field: "type", label: "col.type", kind: "words", choices: SHELL_TYPES, required: true, readOnly: deckReadOnly },
    { field: "material", label: "col.material", kind: "names", choices: (m) => m.materials.map((x) => x.id), required: true, readOnly: deckReadOnly },
    { field: "thickness", label: "col.thickness", kind: "number", quantity: "sectionLength", required: true, readOnly: deckReadOnly },
  ],
  rows: (model: Model) => model.area_sections.map(rowFromAreaSection),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const existingById = new Map(draft.area_sections.map((s) => [s.id, s]));
    const parsedSets: { key: string; sec: AreaSection }[] = [];
    const renames: { key: string; to: string }[] = [];

    for (const item of change.set) {
      const orig = existingById.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      if (isDeck(orig)) {
        const firstField = Object.keys(item.values)[0] ?? "name";
        errors.push({ key: item.key, field: firstField, message: t("tbl.err.readOnlyCell") });
        continue;
      }
      const merged = mergeRowValues(rowFromAreaSection(orig).values, item.values);
      const sec = parseAreaSection(merged, item.key, orig, errors);
      if (!sec) continue;
      parsedSets.push({ key: item.key, sec });
      if (sec.id !== item.key) renames.push({ key: item.key, to: sec.id });
    }

    const { phase1, phase2 } = buildRenamePasses(
      draft.area_sections.map((s) => s.id),
      renames,
    );
    const currentKey = new Map<string, string>();
    for (const s of draft.area_sections) currentKey.set(s.id, s.id);

    for (const step of phase1) {
      const s = draft.area_sections.find((x) => x.id === step.from);
      if (!s) continue;
      try {
        upsertAreaSectionInPlace(draft, step.from, { ...s, id: step.to });
        currentKey.set(step.origKey, step.to);
      } catch (err) {
        errors.push({ key: step.origKey, field: mapAreaSectionErrorField(err), message: editErrorText(err) });
      }
    }

    const phase2Map = new Map(phase2.map((p) => [p.origKey, p]));
    for (const { key, sec } of parsedSets) {
      const curId = currentKey.get(key) ?? key;
      const p2 = phase2Map.get(key);
      const targetId = p2 ? p2.to : sec.id;
      try {
        upsertAreaSectionInPlace(draft, curId, { ...sec, id: targetId });
        currentKey.set(key, targetId);
      } catch (err) {
        errors.push({ key, field: mapAreaSectionErrorField(err), message: editErrorText(err) });
      }
    }

    for (let i = 0; i < change.add.length; i++) {
      const addKey = `add:${i}`;
      const sec = parseAreaSection(change.add[i], addKey, undefined, errors);
      if (!sec) continue;
      try {
        upsertAreaSectionInPlace(draft, null, sec);
      } catch (err) {
        errors.push({ key: addKey, field: mapAreaSectionErrorField(err), message: editErrorText(err) });
      }
    }

    for (const id of change.remove) {
      const orig = draft.area_sections.find((s) => s.id === id);
      if (!orig) {
        errors.push({ key: id, field: "name", message: t("tbl.err.missingRow", { key: id }) });
        continue;
      }
      if (isDeck(orig)) {
        errors.push({ key: id, field: "name", message: t("tbl.err.readOnlyCell") });
        continue;
      }
      try {
        deleteAreaSectionInPlace(draft, id);
      } catch (err) {
        errors.push({ key: id, field: mapAreaSectionErrorField(err), message: editErrorText(err) });
      }
    }
  },
};
