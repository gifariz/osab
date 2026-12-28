// Editable table definitions for Pier Labels, Spandrel Labels, Wall Label Assignments, Groups, and Group Assignments (STEP 21).

import { t } from "./helpers";
import type { Group, Id, Model, PierLabel, SpandrelLabel } from "../types";
import { mergeRowValues, optText, reqText, reqWord } from "./helpers";
import { ALL } from "../groups";
import { renameGroupInStages, stageGroupUses } from "../stages";
import { renameWallLabels } from "../wallLabels";
import type { ColumnDef, RowValues, TableChange, TableDef, TableError, TableRow } from "./types";

// ── Pier Labels ─────────────────────────────────────────────────────────────────────────────────

export const pierLabelsTableDef: TableDef = {
  id: "pierLabels",
  keyField: "id",
  columns: [
    { field: "id", label: "col.label", kind: "text", required: true },
    { field: "color", label: "col.color", kind: "text" },
  ],
  rows(model: Model): TableRow[] {
    return (model.pier_labels ?? []).map((l) => ({
      key: l.id,
      values: { id: l.id, color: l.color ?? "" },
    }));
  },
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const existing = draft.pier_labels ?? [];
    const byId = new Map(existing.map((l) => [l.id, l]));
    const removed = new Set(change.remove);
    for (const id of change.remove) {
      if (!byId.has(id)) {
        errors.push({ key: id, field: "id", message: t("tbl.err.unknownRef", { id }) });
        continue;
      }
      const used = draft.frames.some((f) => f.pier === id) || draft.areas.some((a) => a.pier === id);
      if (used) errors.push({ key: id, field: "id", message: t("tbl.err.labelAssigned", { id }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byId.has(u.key)) errors.push({ key: u.key, field: "id", message: t("tbl.err.unknownRef", { id: u.key }) });
      else if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const next: PierLabel[] = [];
    const seen = new Set<Id>();
    const renames = new Map<Id, Id>();

    for (const l of existing) {
      if (removed.has(l.id)) continue;
      const merged = updates.has(l.id) ? mergeRowValues({ id: l.id, color: l.color ?? "" }, updates.get(l.id)!) : { id: l.id, color: l.color ?? "" };
      const id = reqText(merged.id, l.id, "id", errors);
      const color = optText(merged.color);
      if (id === null) continue;
      if (seen.has(id)) {
        errors.push({ key: l.id, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        continue;
      }
      seen.add(id);
      if (id !== l.id) renames.set(l.id, id);
      next.push(color ? { id, color } : { id });
    }
    change.add.forEach((v, i) => {
      const rk = `add:${i}`;
      const id = reqText(v.id, rk, "id", errors);
      const color = optText(v.color);
      if (id === null) return;
      if (seen.has(id)) {
        errors.push({ key: rk, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      seen.add(id);
      next.push(color ? { id, color } : { id });
    });
    if (errors.length) return;

    draft.pier_labels = next;
    if (renames.size) renameWallLabels(draft, "pier", renames);
  },
};

// ── Spandrel Labels ─────────────────────────────────────────────────────────────────────────────

export const spandrelLabelsTableDef: TableDef = {
  id: "spandrelLabels",
  keyField: "id",
  columns: [
    { field: "id", label: "col.label", kind: "text", required: true },
    { field: "multi_story", label: "col.multiStory", kind: "bool" },
    { field: "color", label: "col.color", kind: "text" },
  ],
  rows(model: Model): TableRow[] {
    return (model.spandrel_labels ?? []).map((l) => ({
      key: l.id,
      values: { id: l.id, multi_story: Boolean(l.multi_story), color: l.color ?? "" },
    }));
  },
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const existing = draft.spandrel_labels ?? [];
    const byId = new Map(existing.map((l) => [l.id, l]));
    const removed = new Set(change.remove);
    for (const id of change.remove) {
      if (!byId.has(id)) {
        errors.push({ key: id, field: "id", message: t("tbl.err.unknownRef", { id }) });
        continue;
      }
      const used = draft.frames.some((f) => f.spandrel === id) || draft.areas.some((a) => a.spandrel === id);
      if (used) errors.push({ key: id, field: "id", message: t("tbl.err.labelAssigned", { id }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byId.has(u.key)) errors.push({ key: u.key, field: "id", message: t("tbl.err.unknownRef", { id: u.key }) });
      else if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const next: SpandrelLabel[] = [];
    const seen = new Set<Id>();
    const renames = new Map<Id, Id>();

    for (const l of existing) {
      if (removed.has(l.id)) continue;
      const base: RowValues = { id: l.id, multi_story: Boolean(l.multi_story), color: l.color ?? "" };
      const merged = updates.has(l.id) ? mergeRowValues(base, updates.get(l.id)!) : base;
      const id = reqText(merged.id, l.id, "id", errors);
      const color = optText(merged.color);
      const multi = Boolean(merged.multi_story);
      if (id === null) continue;
      if (seen.has(id)) {
        errors.push({ key: l.id, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        continue;
      }
      seen.add(id);
      if (id !== l.id) renames.set(l.id, id);
      next.push({ id, ...(multi ? { multi_story: true } : {}), ...(color ? { color } : {}) });
    }
    change.add.forEach((v, i) => {
      const rk = `add:${i}`;
      const id = reqText(v.id, rk, "id", errors);
      const color = optText(v.color);
      const multi = Boolean(v.multi_story);
      if (id === null) return;
      if (seen.has(id)) {
        errors.push({ key: rk, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      seen.add(id);
      next.push({ id, ...(multi ? { multi_story: true } : {}), ...(color ? { color } : {}) });
    });
    if (errors.length) return;

    draft.spandrel_labels = next;
    if (renames.size) renameWallLabels(draft, "spandrel", renames);
  },
};

// ── Wall Label Assignments ──────────────────────────────────────────────────────────────────────

const WALL_KINDS = ["frame", "area"] as const;
type WallKind = (typeof WALL_KINDS)[number];

function wallAssignKey(kind: WallKind, id: Id): string {
  return `${kind}\x00${id}`;
}

export const wallLabelAssignmentsTableDef: TableDef = {
  id: "wallLabelAssignments",
  columns: [
    { field: "kind", label: "col.objectKind", kind: "words", required: true, choices: WALL_KINDS },
    {
      field: "object",
      label: "col.object",
      kind: "names",
      required: true,
      choices: (m, row) => (row?.values.kind === "frame" ? m.frames.map((f) => f.id) : m.areas.map((a) => a.id)),
    },
    { field: "pier", label: "col.pier", kind: "names", choices: (m) => (m.pier_labels ?? []).map((l) => l.id) },
    { field: "spandrel", label: "col.spandrel", kind: "names", choices: (m) => (m.spandrel_labels ?? []).map((l) => l.id) },
  ],
  rows(model: Model): TableRow[] {
    const out: TableRow[] = [];
    for (const f of model.frames) {
      if (f.pier || f.spandrel) {
        out.push({ key: wallAssignKey("frame", f.id), values: { kind: "frame", object: f.id, pier: f.pier ?? "", spandrel: f.spandrel ?? "" } });
      }
    }
    for (const a of model.areas) {
      if (a.pier || a.spandrel) {
        out.push({ key: wallAssignKey("area", a.id), values: { kind: "area", object: a.id, pier: a.pier ?? "", spandrel: a.spandrel ?? "" } });
      }
    }
    return out;
  },
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const current = wallLabelAssignmentsTableDef.rows(draft);
    const byKey = new Map(current.map((r) => [r.key, r]));
    const removed = new Set(change.remove);
    for (const key of change.remove) {
      if (!byKey.has(key)) errors.push({ key, field: "object", message: t("tbl.err.unknownRef", { id: key }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byKey.has(u.key)) errors.push({ key: u.key, field: "object", message: t("tbl.err.unknownRef", { id: u.key }) });
      else if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const pierIds = new Set((draft.pier_labels ?? []).map((l) => l.id));
    const spandrelIds = new Set((draft.spandrel_labels ?? []).map((l) => l.id));
    const entries: { kind: WallKind; id: Id; pier?: Id; spandrel?: Id }[] = [];
    const seen = new Set<string>();

    const parseRow = (rowKey: string, values: RowValues) => {
      const kind = reqWord(values.kind, WALL_KINDS, rowKey, "kind", errors);
      const id = reqText(values.object, rowKey, "object", errors);
      const pier = optText(values.pier);
      const spandrel = optText(values.spandrel);
      if (kind === null || id === null) return;
      const exists = kind === "frame" ? draft.frames.some((f) => f.id === id) : draft.areas.some((a) => a.id === id);
      if (!exists) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.unknownRef", { id }) });
        return;
      }
      if (pier && !pierIds.has(pier)) {
        errors.push({ key: rowKey, field: "pier", message: t("tbl.err.unknownRef", { id: pier }) });
        return;
      }
      if (spandrel && !spandrelIds.has(spandrel)) {
        errors.push({ key: rowKey, field: "spandrel", message: t("tbl.err.unknownRef", { id: spandrel }) });
        return;
      }
      const key = wallAssignKey(kind, id);
      if (seen.has(key)) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      seen.add(key);
      entries.push({ kind, id, pier, spandrel });
    };

    for (const r of current) {
      if (removed.has(r.key)) continue;
      const merged = updates.has(r.key) ? mergeRowValues(r.values, updates.get(r.key)!) : r.values;
      parseRow(r.key, merged);
    }
    change.add.forEach((v, i) => parseRow(`add:${i}`, v));
    if (errors.length) return;

    for (const f of draft.frames) {
      delete f.pier;
      delete f.spandrel;
    }
    for (const a of draft.areas) {
      delete a.pier;
      delete a.spandrel;
    }
    for (const e of entries) {
      const obj = e.kind === "frame" ? draft.frames.find((f) => f.id === e.id)! : draft.areas.find((a) => a.id === e.id)!;
      if (e.pier) obj.pier = e.pier;
      if (e.spandrel) obj.spandrel = e.spandrel;
    }
  },
};

// ── Groups ──────────────────────────────────────────────────────────────────────────────────────

export const groupsTableDef: TableDef = {
  id: "groups",
  keyField: "id",
  columns: [
    { field: "id", label: "col.group", kind: "text", required: true },
    { field: "color", label: "col.color", kind: "text" },
  ],
  rows(model: Model): TableRow[] {
    return (model.groups ?? []).map((g) => ({
      key: g.id,
      values: { id: g.id, color: g.color ?? "" },
    }));
  },
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const existing = draft.groups ?? [];
    const byId = new Map(existing.map((g) => [g.id, g]));
    const removed = new Set(change.remove);
    for (const id of change.remove) {
      if (!byId.has(id)) {
        errors.push({ key: id, field: "id", message: t("tbl.err.unknownRef", { id }) });
        continue;
      }
      const stages = stageGroupUses(draft, id);
      if (stages.length) errors.push({ key: id, field: "id", message: t("err.groupInStage", { id, list: stages.join(", ") }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byId.has(u.key)) errors.push({ key: u.key, field: "id", message: t("tbl.err.unknownRef", { id: u.key }) });
      else if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const next: Group[] = [];
    const seen = new Set<Id>();
    const renames: { from: Id; to: Id }[] = [];
    const isAll = (id: Id) => id.toLowerCase() === ALL.toLowerCase();

    for (const g of existing) {
      if (removed.has(g.id)) continue;
      const merged = updates.has(g.id) ? mergeRowValues({ id: g.id, color: g.color ?? "" }, updates.get(g.id)!) : { id: g.id, color: g.color ?? "" };
      const id = reqText(merged.id, g.id, "id", errors);
      const color = optText(merged.color);
      if (id === null) continue;
      if (seen.has(id)) {
        errors.push({ key: g.id, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        continue;
      }
      seen.add(id);
      if (id !== g.id) {
        if (isAll(id)) errors.push({ key: g.id, field: "id", message: t("err.groupAll") });
        renames.push({ from: g.id, to: id });
      }
      const copy: Group = { ...g, id };
      if (color) copy.color = color;
      else delete copy.color;
      next.push(copy);
    }
    change.add.forEach((v, i) => {
      const rk = `add:${i}`;
      const id = reqText(v.id, rk, "id", errors);
      const color = optText(v.color);
      if (id === null) return;
      if (seen.has(id)) {
        errors.push({ key: rk, field: "id", message: t("tbl.err.duplicateRow", { id }) });
        return;
      }
      if (isAll(id)) errors.push({ key: rk, field: "id", message: t("err.groupAll") });
      seen.add(id);
      next.push(color ? { id, color } : { id });
    });
    if (errors.length) return;
    draft.groups = next;
    // The construction stages follow the new names, in two passes so two groups can swap names.
    renames.forEach((r, i) => renameGroupInStages(draft, r.from, `\x00group${i}`));
    renames.forEach((r, i) => renameGroupInStages(draft, `\x00group${i}`, r.to));
  },
};

// ── Group Assignments (members of groups) ───────────────────────────────────────────────────────

const GROUP_MEMBER_KINDS = ["node", "frame", "link", "area"] as const;
type GroupMemberKind = (typeof GROUP_MEMBER_KINDS)[number];

const KIND_TO_FIELD: Record<GroupMemberKind, "nodes" | "frames" | "links" | "areas"> = {
  node: "nodes",
  frame: "frames",
  link: "links",
  area: "areas",
};

function groupMemberKey(group: Id, kind: GroupMemberKind, object: Id): string {
  return `${group}\x00${kind}\x00${object}`;
}

const GROUP_ASSIGN_COLUMNS: readonly ColumnDef[] = [
  { field: "group", label: "col.group", kind: "names", required: true, choices: (m) => (m.groups ?? []).map((g) => g.id) },
  { field: "kind", label: "col.objectKind", kind: "words", required: true, choices: GROUP_MEMBER_KINDS },
  {
    field: "object",
    label: "col.objects",
    kind: "names",
    required: true,
    choices: (m, row) => {
      switch (row?.values.kind) {
        case "node": return m.nodes.map((n) => n.id);
        case "frame": return m.frames.map((f) => f.id);
        case "link": return (m.links ?? []).map((l) => l.id);
        case "area": return m.areas.map((a) => a.id);
        default: return [];
      }
    },
  },
];

function buildGroupAssignRows(model: Model): TableRow[] {
  const out: TableRow[] = [];
  for (const g of model.groups ?? []) {
    for (const kind of GROUP_MEMBER_KINDS) {
      const list = g[KIND_TO_FIELD[kind]] ?? [];
      for (const obj of list) {
        out.push({ key: groupMemberKey(g.id, kind, obj), values: { group: g.id, kind, object: obj } });
      }
    }
  }
  return out;
}

export const groupAssignmentsTableDef: TableDef = {
  id: "groupAssignments",
  columns: GROUP_ASSIGN_COLUMNS,
  rows: buildGroupAssignRows,
  apply(draft: Model, change: TableChange, errors: TableError[]): void {
    const current = buildGroupAssignRows(draft);
    const byKey = new Map(current.map((r) => [r.key, r]));
    const removed = new Set(change.remove);
    for (const key of change.remove) {
      if (!byKey.has(key)) errors.push({ key, field: "object", message: t("tbl.err.unknownRef", { id: key }) });
    }
    const updates = new Map<string, RowValues>();
    for (const u of change.set) {
      if (!byKey.has(u.key)) errors.push({ key: u.key, field: "object", message: t("tbl.err.unknownRef", { id: u.key }) });
      else if (!removed.has(u.key)) updates.set(u.key, u.values);
    }
    if (errors.length) return;

    const groupsById = new Map((draft.groups ?? []).map((g) => [g.id, g]));
    const nodeIds = new Set(draft.nodes.map((n) => n.id));
    const frameIds = new Set(draft.frames.map((f) => f.id));
    const linkIds = new Set((draft.links ?? []).map((l) => l.id));
    const areaIds = new Set(draft.areas.map((a) => a.id));

    const entries: { group: Id; kind: GroupMemberKind; object: Id }[] = [];
    const seen = new Set<string>();

    const parseRow = (rowKey: string, values: RowValues) => {
      const group = reqText(values.group, rowKey, "group", errors);
      const kind = reqWord(values.kind, GROUP_MEMBER_KINDS, rowKey, "kind", errors);
      const object = reqText(values.object, rowKey, "object", errors);
      if (group === null || kind === null || object === null) return;
      if (!groupsById.has(group)) {
        errors.push({ key: rowKey, field: "group", message: t("tbl.err.unknownRef", { id: group }) });
        return;
      }
      const ok =
        kind === "node" ? nodeIds.has(object)
          : kind === "frame" ? frameIds.has(object)
            : kind === "link" ? linkIds.has(object)
              : areaIds.has(object);
      if (!ok) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.unknownRef", { id: object }) });
        return;
      }
      const key = groupMemberKey(group, kind, object);
      if (seen.has(key)) {
        errors.push({ key: rowKey, field: "object", message: t("tbl.err.duplicateRow", { id: object }) });
        return;
      }
      seen.add(key);
      entries.push({ group, kind, object });
    };

    for (const r of current) {
      if (removed.has(r.key)) continue;
      const merged = updates.has(r.key) ? mergeRowValues(r.values, updates.get(r.key)!) : r.values;
      parseRow(r.key, merged);
    }
    change.add.forEach((v, i) => parseRow(`add:${i}`, v));
    if (errors.length) return;

    for (const g of draft.groups ?? []) {
      delete g.nodes;
      delete g.frames;
      delete g.links;
      delete g.areas;
    }
    for (const e of entries) {
      const g = groupsById.get(e.group)!;
      const field = KIND_TO_FIELD[e.kind];
      if (!g[field]) g[field] = [];
      g[field]!.push(e.object);
    }
  },
};
