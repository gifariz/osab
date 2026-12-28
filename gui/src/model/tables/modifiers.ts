// Editable table definitions for Frame Modifiers and Area Modifiers (STEP 21).

import { t } from "./helpers";
import { withModifiers } from "../modifiers";
import { checkModifiers } from "../ops/assigns";
import { AREA_MODIFIERS, FRAME_MODIFIERS, type AreaModifier, type FrameModifier, type Id, type Model } from "../types";
import { editErrorText, mergeRowValues, optNum, reqText, reqWord } from "./helpers";
import type { ColumnDef, RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

const FRAME_MOD_KINDS = ["frame", "section"] as const;
type FrameModKind = (typeof FRAME_MOD_KINDS)[number];

const AREA_MOD_KINDS = ["area", "section"] as const;
type AreaModKind = (typeof AREA_MOD_KINDS)[number];

function modKey(kind: string, id: Id): string {
  return `${kind}\x00${id}`;
}

function parseModKey(key: string): { kind: string; id: Id } | null {
  const sep = key.indexOf("\x00");
  if (sep < 0) return null;
  return { kind: key.slice(0, sep), id: key.slice(sep + 1) };
}

const FRAME_MOD_COLUMNS: readonly ColumnDef[] = [
  { field: "kind", label: "col.objectKind", kind: "words", required: true, choices: FRAME_MOD_KINDS },
  {
    field: "object",
    label: "col.object",
    kind: "names",
    required: true,
    choices: (m, row) => (row?.values.kind === "section" ? m.sections.map((s) => s.id) : m.frames.map((f) => f.id)),
  },
  ...FRAME_MODIFIERS.map((k): ColumnDef => ({ field: k, label: k, kind: "number" })),
];

function buildFrameModRows(model: Model): TableRow[] {
  const out: TableRow[] = [];
  for (const s of model.sections) {
    if (s.modifiers && Object.keys(s.modifiers).length) {
      const values: RowValues = { kind: "section", object: s.id };
      for (const k of FRAME_MODIFIERS) values[k] = s.modifiers[k] ?? 1;
      out.push({ key: modKey("section", s.id), values });
    }
  }
  for (const f of model.frames) {
    if (f.modifiers && Object.keys(f.modifiers).length) {
      const values: RowValues = { kind: "frame", object: f.id };
      for (const k of FRAME_MODIFIERS) values[k] = f.modifiers[k] ?? 1;
      out.push({ key: modKey("frame", f.id), values });
    }
  }
  return out;
}

export const frameModifiersTableDef: TableDef = {
  id: "frameModifiers",
  columns: FRAME_MOD_COLUMNS,
  rows: buildFrameModRows,
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const current = buildFrameModRows(draft);
    const byKey = new Map(current.map((r) => [r.key, r]));
    const removed = new Set(change.remove);
    for (const key of change.remove) {
      if (!byKey.has(key)) errors.push({ key, field: "object", message: t("tbl.err.unknownRef", { id: key }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byKey.has(u.key)) {
        errors.push({ key: u.key, field: "object", message: t("tbl.err.unknownRef", { id: u.key }) });
        continue;
      }
      if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const entries: { rowKey: string; kind: FrameModKind; id: Id; values: Partial<Record<FrameModifier, number | undefined>> }[] = [];
    const seen = new Set<string>();

    const parseEntry = (rowKey: string, values: RowValues) => {
      const kind = reqWord(values.kind, FRAME_MOD_KINDS, rowKey, "kind", errors);
      const id = reqText(values.object, rowKey, "object", errors);
      const mods: Partial<Record<FrameModifier, number | undefined>> = {};
      for (const k of FRAME_MODIFIERS) {
        const v = optNum(values[k], rowKey, k, errors);
        if (v !== undefined && v !== null) mods[k] = v;
      }
      if (kind === null || id === null) return;
      const exists = kind === "section" ? draft.sections.some((s) => s.id === id) : draft.frames.some((f) => f.id === id);
      if (!exists) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.unknownRef", { id }) });
        return;
      }
      const key = modKey(kind, id);
      if (seen.has(key)) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      seen.add(key);
      try {
        checkModifiers("frame", withModifiers(FRAME_MODIFIERS, undefined, mods));
      } catch (e) {
        errors.push({ key: rowKey, field: "", message: editErrorText(e) });
        return;
      }
      entries.push({ rowKey, kind, id, values: mods });
    };

    for (const r of current) {
      if (removed.has(r.key)) continue;
      const merged = updates.has(r.key) ? mergeRowValues(r.values, updates.get(r.key)!) : r.values;
      parseEntry(r.key, merged);
    }
    change.add.forEach((v, i) => parseEntry(`add:${i}`, v));
    if (errors.length) return;

    // Clear removed or moved rows first.
    for (const r of current) {
      const parsed = parseModKey(r.key);
      if (!parsed) continue;
      if (parsed.kind === "section") {
        const s = draft.sections.find((x) => x.id === parsed.id);
        if (s) delete s.modifiers;
      } else {
        const f = draft.frames.find((x) => x.id === parsed.id);
        if (f) delete f.modifiers;
      }
    }
    for (const e of entries) {
      const cleaned = withModifiers(FRAME_MODIFIERS, undefined, e.values);
      if (e.kind === "section") {
        const s = draft.sections.find((x) => x.id === e.id)!;
        if (cleaned) s.modifiers = cleaned;
        else delete s.modifiers;
      } else {
        const f = draft.frames.find((x) => x.id === e.id)!;
        if (cleaned) f.modifiers = cleaned;
        else delete f.modifiers;
      }
    }
  },
};

const AREA_MOD_COLUMNS: readonly ColumnDef[] = [
  { field: "kind", label: "col.objectKind", kind: "words", required: true, choices: AREA_MOD_KINDS },
  {
    field: "object",
    label: "col.object",
    kind: "names",
    required: true,
    choices: (m, row) => (row?.values.kind === "section" ? m.area_sections.map((s) => s.id) : m.areas.map((a) => a.id)),
  },
  ...AREA_MODIFIERS.map((k): ColumnDef => ({ field: k, label: k, kind: "number" })),
];

function buildAreaModRows(model: Model): TableRow[] {
  const out: TableRow[] = [];
  for (const s of model.area_sections) {
    if (s.modifiers && Object.keys(s.modifiers).length) {
      const values: RowValues = { kind: "section", object: s.id };
      for (const k of AREA_MODIFIERS) values[k] = s.modifiers[k] ?? 1;
      out.push({ key: modKey("section", s.id), values });
    }
  }
  for (const a of model.areas) {
    if (a.modifiers && Object.keys(a.modifiers).length) {
      const values: RowValues = { kind: "area", object: a.id };
      for (const k of AREA_MODIFIERS) values[k] = a.modifiers[k] ?? 1;
      out.push({ key: modKey("area", a.id), values });
    }
  }
  return out;
}

export const areaModifiersTableDef: TableDef = {
  id: "areaModifiers",
  columns: AREA_MOD_COLUMNS,
  rows: buildAreaModRows,
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const current = buildAreaModRows(draft);
    const byKey = new Map(current.map((r) => [r.key, r]));
    const removed = new Set(change.remove);
    for (const key of change.remove) {
      if (!byKey.has(key)) errors.push({ key, field: "object", message: t("tbl.err.unknownRef", { id: key }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byKey.has(u.key)) {
        errors.push({ key: u.key, field: "object", message: t("tbl.err.unknownRef", { id: u.key }) });
        continue;
      }
      if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const entries: { rowKey: string; kind: AreaModKind; id: Id; values: Partial<Record<AreaModifier, number | undefined>> }[] = [];
    const seen = new Set<string>();

    const parseEntry = (rowKey: string, values: RowValues) => {
      const kind = reqWord(values.kind, AREA_MOD_KINDS, rowKey, "kind", errors);
      const id = reqText(values.object, rowKey, "object", errors);
      const mods: Partial<Record<AreaModifier, number | undefined>> = {};
      for (const k of AREA_MODIFIERS) {
        const v = optNum(values[k], rowKey, k, errors);
        if (v !== undefined && v !== null) mods[k] = v;
      }
      if (kind === null || id === null) return;
      const exists = kind === "section" ? draft.area_sections.some((s) => s.id === id) : draft.areas.some((a) => a.id === id);
      if (!exists) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.unknownRef", { id }) });
        return;
      }
      const key = modKey(kind, id);
      if (seen.has(key)) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      seen.add(key);
      try {
        checkModifiers("area", withModifiers(AREA_MODIFIERS, undefined, mods));
      } catch (e) {
        errors.push({ key: rowKey, field: "", message: editErrorText(e) });
        return;
      }
      entries.push({ rowKey, kind, id, values: mods });
    };

    for (const r of current) {
      if (removed.has(r.key)) continue;
      const merged = updates.has(r.key) ? mergeRowValues(r.values, updates.get(r.key)!) : r.values;
      parseEntry(r.key, merged);
    }
    change.add.forEach((v, i) => parseEntry(`add:${i}`, v));
    if (errors.length) return;

    for (const r of current) {
      const parsed = parseModKey(r.key);
      if (!parsed) continue;
      if (parsed.kind === "section") {
        const s = draft.area_sections.find((x) => x.id === parsed.id);
        if (s) delete s.modifiers;
      } else {
        const a = draft.areas.find((x) => x.id === parsed.id);
        if (a) delete a.modifiers;
      }
    }
    for (const e of entries) {
      const cleaned = withModifiers(AREA_MODIFIERS, undefined, e.values);
      if (e.kind === "section") {
        const s = draft.area_sections.find((x) => x.id === e.id)!;
        if (cleaned) s.modifiers = cleaned;
        else delete s.modifiers;
      } else {
        const a = draft.areas.find((x) => x.id === e.id)!;
        if (cleaned) a.modifiers = cleaned;
        else delete a.modifiers;
      }
    }
  },
};
