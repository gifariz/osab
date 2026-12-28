// Editable table definitions for Areas (section, angle, diaphragm; corners read-only) and Area Loads (STEP 18).

import { t } from "./helpers";
import { deleteObjectsInPlace } from "../ops/objects";
import { EditError } from "../ops/shared";
import { renameObjectsInPlace } from "../relabel";
import type { Area, AreaLoad, Id, LoadDir, LoadPattern, Model } from "../types";
import { editErrorText, mergeRowValues, optNum, optText, reqNum, reqText, reqWord } from "./helpers";
import { LOAD_DIRS } from "./loads";
import type { RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

function rowFromArea(a: Area): TableRow {
  return {
    key: a.id,
    values: {
      name: a.id,
      corners: a.nodes.join(", "),
      section: a.section,
      angle: a.angle ?? 0,
      diaphragm: a.diaphragm ?? "",
    },
  };
}

function isOpeningRow(row: TableRow, m: Model): boolean {
  return !!m.areas.find((a) => a.id === row.key)?.opening;
}

export const areasTableDef: TableDef = {
  id: "areas",
  keyField: "name",
  allowAdd: false,
  columns: [
    { field: "name", label: "col.area", kind: "text", required: true },
    { field: "corners", label: "col.joints", kind: "text", readOnly: true },
    {
      field: "section",
      label: "col.section",
      kind: "names",
      choices: (m) => ["", ...m.area_sections.map((s) => s.id)],
      readOnly: isOpeningRow,
    },
    { field: "angle", label: "col.angle", kind: "number", readOnly: isOpeningRow },
    {
      field: "diaphragm",
      label: "col.diaphragm",
      kind: "names",
      choices: (m) => ["", ...(m.diaphragms ?? []).map((d) => d.id)],
      readOnly: isOpeningRow,
    },
  ],
  rows: (model: Model) => model.areas.map(rowFromArea),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const byId = new Map<Id, Area>(draft.areas.map((a) => [a.id, a]));
    const secIds = new Set<Id>(draft.area_sections.map((s) => s.id));
    const diaphIds = new Set<Id>((draft.diaphragms ?? []).map((d) => d.id));
    const removedSet = new Set<Id>(change.remove);

    if (change.add.length > 0) {
      errors.push({ key: "add:0", field: "corners", message: t("tbl.err.readOnlyCell") });
    }

    const updates: Array<{
      key: Id;
      newId: Id;
      section: Id;
      angle: number;
      diaphragm: Id | undefined;
    }> = [];
    const renames = new Map<Id, Id>();

    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const orig = byId.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromArea(orig).values, item.values);
      const start = errors.length;
      const newId = reqText(merged.name, item.key, "name", errors);
      if (orig.opening) {
        if (item.values.section !== undefined && item.values.section !== orig.section) {
          errors.push({ key: item.key, field: "section", message: t("tbl.err.readOnlyCell") });
        }
        if (item.values.angle !== undefined && item.values.angle !== (orig.angle ?? 0)) {
          errors.push({ key: item.key, field: "angle", message: t("tbl.err.readOnlyCell") });
        }
        if (item.values.diaphragm !== undefined && item.values.diaphragm !== (orig.diaphragm ?? "")) {
          errors.push({ key: item.key, field: "diaphragm", message: t("tbl.err.readOnlyCell") });
        }
        if (errors.length === start && newId) {
          if (newId !== item.key) renames.set(item.key, newId);
          updates.push({ key: item.key, newId, section: "", angle: 0, diaphragm: undefined });
        }
        continue;
      }

      const section = optText(merged.section) ?? "";
      const angle = optNum(merged.angle, item.key, "angle", errors) ?? 0;
      const diaphragm = optText(merged.diaphragm);
      if (section && !secIds.has(section)) {
        errors.push({ key: item.key, field: "section", message: t("tbl.err.unknownRef", { id: section }) });
      }
      if (diaphragm && !diaphIds.has(diaphragm)) {
        errors.push({ key: item.key, field: "diaphragm", message: t("tbl.err.unknownRef", { id: diaphragm }) });
      }
      if (errors.length === start && newId) {
        if (newId !== item.key) renames.set(item.key, newId);
        updates.push({ key: item.key, newId, section, angle, diaphragm });
      }
    }

    for (const key of change.remove) {
      if (!byId.has(key)) {
        errors.push({ key, field: "name", message: t("tbl.err.missingRow", { key }) });
      }
    }

    // Check duplicate final names
    const finalNames = new Set<Id>();
    for (const a of draft.areas) {
      if (removedSet.has(a.id)) continue;
      const target = renames.get(a.id) ?? a.id;
      if (finalNames.has(target)) {
        errors.push({ key: a.id, field: "name", message: t("tbl.err.duplicateRow", { id: target }) });
      } else {
        finalNames.add(target);
      }
    }

    if (errors.length > 0) return;

    for (const u of updates) {
      const a = byId.get(u.key)!;
      if (!a.opening) {
        a.section = u.section;
        if (u.angle) a.angle = u.angle;
        else delete a.angle;
        if (u.diaphragm) a.diaphragm = u.diaphragm;
        else delete a.diaphragm;
      }
    }

    if (renames.size > 0) {
      try {
        renameObjectsInPlace(draft, { nodes: new Map(), frames: new Map(), areas: renames, links: new Map() });
      } catch (e) {
        if (e instanceof EditError) {
          errors.push({ key: [...renames.keys()][0], field: "name", message: editErrorText(e) });
          return;
        }
        throw e;
      }
    }

    if (change.remove.length > 0) {
      try {
        deleteObjectsInPlace(draft, [], [], [], change.remove);
      } catch (e) {
        if (e instanceof EditError) {
          errors.push({ key: change.remove[0], field: "name", message: editErrorText(e) });
        } else {
          throw e;
        }
      }
    }
  },
};

function parsePosKey(key: string): { pattern: Id; index: number } | null {
  const sep = key.lastIndexOf("\0");
  if (sep < 0) return null;
  const pattern = key.slice(0, sep);
  const index = Number(key.slice(sep + 1));
  if (!Number.isInteger(index) || index < 0) return null;
  return { pattern, index };
}

function rowFromAreaLoad(pattern: Id, idx: number, al: AreaLoad): TableRow {
  return {
    key: `${pattern}\0${idx}`,
    values: { pattern, area: al.area, dir: al.dir, q: al.q },
  };
}

export const areaLoadsTableDef: TableDef = {
  id: "areaLoads",
  columns: [
    { field: "pattern", label: "col.loadPattern", kind: "names", required: true, choices: (m) => m.load_patterns.map((p) => p.id) },
    { field: "area", label: "col.area", kind: "names", required: true, choices: (m) => m.areas.filter((a) => !a.opening).map((a) => a.id) },
    { field: "dir", label: "col.direction", kind: "words", required: true, choices: LOAD_DIRS },
    { field: "q", label: "q", kind: "number", quantity: "forcePerArea", required: true },
  ],
  rows(model: Model): TableRow[] {
    const out: TableRow[] = [];
    for (const p of model.load_patterns) {
      p.area_loads.forEach((al, i) => out.push(rowFromAreaLoad(p.id, i, al)));
    }
    return out;
  },
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const patById = new Map<Id, LoadPattern>(draft.load_patterns.map((p) => [p.id, p]));
    const areaById = new Map<Id, Area>(draft.areas.map((a) => [a.id, a]));
    const removedSet = new Set<string>(change.remove);

    const buildLoad = (raw: RowValues, key: string): { pattern: Id; load: AreaLoad } | null => {
      const start = errors.length;
      const pattern = reqText(raw.pattern, key, "pattern", errors);
      const area = reqText(raw.area, key, "area", errors);
      const dir = reqWord(raw.dir, LOAD_DIRS, key, "dir", errors) as LoadDir | null;
      const q = reqNum(raw.q, key, "q", errors);
      if (errors.length > start || !pattern || !area || !dir || q === null) return null;
      if (!patById.has(pattern)) {
        errors.push({ key, field: "pattern", message: t("tbl.err.unknownRef", { id: pattern }) });
        return null;
      }
      const a = areaById.get(area);
      if (!a || a.opening) {
        errors.push({ key, field: "area", message: t("tbl.err.unknownRef", { id: area }) });
        return null;
      }
      return { pattern, load: { area, dir, q } };
    };

    const deletions: Array<{ pattern: Id; index: number }> = [];
    for (const key of change.remove) {
      const pos = parsePosKey(key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.area_loads.length) {
        errors.push({ key, field: "pattern", message: t("tbl.err.missingRow", { key }) });
      } else {
        deletions.push(pos);
      }
    }

    const updates: Array<{ pos: { pattern: Id; index: number }; next: { pattern: Id; load: AreaLoad } }> = [];
    for (const item of change.set) {
      if (removedSet.has(item.key)) continue;
      const pos = parsePosKey(item.key);
      const pat = pos ? patById.get(pos.pattern) : undefined;
      if (!pos || !pat || pos.index >= pat.area_loads.length) {
        errors.push({ key: item.key, field: "pattern", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const orig = pat.area_loads[pos.index];
      const merged = mergeRowValues(rowFromAreaLoad(pos.pattern, pos.index, orig).values, item.values);
      const built = buildLoad(merged, item.key);
      if (built) updates.push({ pos, next: built });
    }

    const additions: Array<{ pattern: Id; load: AreaLoad }> = [];
    for (let i = 0; i < change.add.length; i++) {
      const built = buildLoad(change.add[i], `add:${i}`);
      if (built) additions.push(built);
    }

    if (errors.length > 0) return;

    const slots = new Map<Id, Array<AreaLoad | null>>();
    for (const p of draft.load_patterns) slots.set(p.id, [...p.area_loads]);

    for (const d of deletions) slots.get(d.pattern)![d.index] = null;
    for (const u of updates) {
      if (u.next.pattern === u.pos.pattern) {
        slots.get(u.pos.pattern)![u.pos.index] = u.next.load;
      } else {
        slots.get(u.pos.pattern)![u.pos.index] = null;
        slots.get(u.next.pattern)!.push(u.next.load);
      }
    }
    for (const a of additions) slots.get(a.pattern)!.push(a.load);

    for (const p of draft.load_patterns) {
      p.area_loads = slots.get(p.id)!.filter((x): x is AreaLoad => x !== null);
    }
  },
};
