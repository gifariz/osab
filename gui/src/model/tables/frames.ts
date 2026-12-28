// Editable table definition for Frames (name, joints i and j, section, material, angle).

import { t } from "./helpers";
import { dist, pos } from "../geometry";
import { assignFrameInPlace } from "../ops/assigns";
import { addFrameInPlace, deleteObjectsInPlace } from "../ops/objects";
import { EditError, SAME_POINT, compositeMaterial } from "../ops/shared";
import { renameObjectsInPlace } from "../relabel";
import type { Frame, Id, Model } from "../types";
import { editErrorText, mergeRowValues, optNum, optText, reqText } from "./helpers";
import type { TableChange, TableDef, TableError, TableRow } from "./types";

function rowFromFrame(e: Frame): TableRow {
  return {
    key: e.id,
    values: {
      name: e.id,
      i: e.nodes[0],
      j: e.nodes[1],
      section: e.section,
      material: e.material,
      angle: e.angle ?? 0,
    },
  };
}

/** The two joints of a frame as one key, whichever way it runs. */
const pairOf = (nodes: readonly Id[]) => [...nodes].sort().join("\0");

function mapFrameErrorField(err: unknown): string {
  if (!(err instanceof EditError)) return "";
  switch (err.key) {
    case "err.unknownJoint":
    case "err.memberSameJoint":
    case "err.memberExists":
      return "i";
    case "err.defineSection":
    case "err.npTrussFrame":
    case "err.npTrussDraw":
      return "section";
    case "err.defineMaterial":
    case "err.frameMaterial":
      return "material";
    default:
      return "name";
  }
}

export const framesTableDef: TableDef = {
  id: "frames",
  keyField: "name",
  columns: [
    { field: "name", label: "col.frame", kind: "text", required: true },
    { field: "i", label: "col.jointI", kind: "names", choices: (m) => m.nodes.map((n) => n.id), required: true },
    { field: "j", label: "col.jointJ", kind: "names", choices: (m) => m.nodes.map((n) => n.id), required: true },
    { field: "section", label: "col.section", kind: "names", choices: (m) => ["", ...m.sections.map((s) => s.id)] },
    { field: "material", label: "col.material", kind: "names", choices: (m) => ["", ...m.materials.map((x) => x.id)] },
    { field: "angle", label: "col.angle", kind: "number", quantity: "angle" },
  ],
  rows: (model: Model) => model.frames.map(rowFromFrame),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const byId = new Map<Id, Frame>(draft.frames.map((e) => [e.id, e]));
    const nodeById = new Map(draft.nodes.map((n) => [n.id, n]));
    const sectionIds = new Set(draft.sections.map((s) => s.id));
    const materialIds = new Set(draft.materials.map((m) => m.id));
    const renames = new Map<Id, Id>();
    const moved: Id[] = [];

    // 1. Apply `set` updates.
    for (const item of change.set) {
      const orig = byId.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromFrame(orig).values, item.values);
      const start = errors.length;
      const newId = reqText(merged.name, item.key, "name", errors);
      const ji = reqText(merged.i, item.key, "i", errors);
      const jj = reqText(merged.j, item.key, "j", errors);
      const section = optText(merged.section) ?? "";
      const material = optText(merged.material) ?? "";
      const angle = optNum(merged.angle, item.key, "angle", errors);

      if (ji !== null && !nodeById.has(ji)) {
        errors.push({ key: item.key, field: "i", message: editErrorText(new EditError("err.unknownJoint")) });
      }
      if (jj !== null && !nodeById.has(jj)) {
        errors.push({ key: item.key, field: "j", message: editErrorText(new EditError("err.unknownJoint")) });
      }
      if (ji !== null && jj !== null && nodeById.has(ji) && nodeById.has(jj)) {
        if (ji === jj || dist(pos(nodeById.get(ji)!), pos(nodeById.get(jj)!)) <= SAME_POINT) {
          errors.push({ key: item.key, field: "j", message: editErrorText(new EditError("err.memberSameJoint")) });
        }
      }
      if (section !== "" && !sectionIds.has(section)) {
        errors.push({ key: item.key, field: "section", message: editErrorText(new EditError("err.defineSection")) });
      }
      const steel = section ? compositeMaterial(draft, section) : undefined;
      if (section !== "" && !steel && !materialIds.has(material)) {
        errors.push({ key: item.key, field: "material", message: editErrorText(new EditError("err.defineMaterial")) });
      }
      if (errors.length > start || newId === null || ji === null || jj === null || angle === null) continue;

      if (pairOf(orig.nodes) !== pairOf([ji, jj])) moved.push(item.key);
      orig.nodes = [ji, jj];
      try {
        assignFrameInPlace(draft, [item.key], {
          section,
          material: section === "" ? "" : (steel ?? material),
          angle: angle ?? 0,
        });
      } catch (err) {
        errors.push({ key: item.key, field: mapFrameErrorField(err), message: editErrorText(err) });
      }
      if (newId !== item.key) renames.set(item.key, newId);
    }

    // One frame between two joints, as when drawing: judged after every row's change, so two frames can trade
    // places. Frames that shared their joints before and stay where they are are left alone.
    const removeSet = new Set<Id>(change.remove);
    if (moved.length > 0) {
      const count = new Map<string, number>();
      for (const e of draft.frames) if (!removeSet.has(e.id)) count.set(pairOf(e.nodes), (count.get(pairOf(e.nodes)) ?? 0) + 1);
      for (const id of moved) {
        if (removeSet.has(id) || count.get(pairOf(byId.get(id)!.nodes))! < 2) continue;
        const err = new EditError("err.memberExists");
        errors.push({ key: id, field: mapFrameErrorField(err), message: editErrorText(err) });
      }
    }

    // 2. Validate and apply renames (frames and links share one namespace).
    if (renames.size > 0) {
      const linkIds = new Set<Id>(draft.links.map((l) => l.id));
      const finalUsed = new Map<Id, Id>();
      let dupFound = false;
      for (const e of draft.frames) {
        if (removeSet.has(e.id)) continue;
        const target = renames.get(e.id) ?? e.id;
        if (linkIds.has(target) || finalUsed.has(target)) {
          const offender = renames.has(e.id) ? e.id : finalUsed.get(target)!;
          errors.push({ key: offender, field: "name", message: t("err.nameExists", { what: t("col.frame"), id: target }) });
          dupFound = true;
        } else {
          finalUsed.set(target, e.id);
        }
      }
      if (!dupFound) {
        renameObjectsInPlace(draft, {
          nodes: new Map(),
          frames: renames,
          links: new Map(),
          areas: new Map(),
        });
      }
    }

    // 3. Apply additions.
    if (change.add.length > 0) {
      const usedIds = new Set<Id>([...draft.frames.map((e) => e.id), ...draft.links.map((l) => l.id)]);
      for (let i = 0; i < change.add.length; i++) {
        const addKey = `add:${i}`;
        const row = change.add[i];
        const start = errors.length;
        const id = reqText(row.name, addKey, "name", errors);
        const ji = reqText(row.i, addKey, "i", errors);
        const jj = reqText(row.j, addKey, "j", errors);
        const section = optText(row.section) ?? "";
        const material = optText(row.material) ?? "";
        const angle = optNum(row.angle, addKey, "angle", errors);
        if (errors.length > start || id === null || ji === null || jj === null || angle === null) continue;
        if (usedIds.has(id)) {
          errors.push({ key: addKey, field: "name", message: t("err.nameExists", { what: t("col.frame"), id }) });
          continue;
        }
        try {
          addFrameInPlace(draft, ji, jj, { type: "frame", section, material }, { id, angle: angle ?? 0, keepEndOrder: true });
          usedIds.add(id);
        } catch (err) {
          errors.push({ key: addKey, field: mapFrameErrorField(err), message: editErrorText(err) });
        }
      }
    }

    // 4. Apply deletions last.
    if (change.remove.length > 0) {
      const currentIds = new Set<Id>(draft.frames.map((e) => e.id));
      const toDelete: Id[] = [];
      for (const id of change.remove) {
        if (!currentIds.has(id)) {
          errors.push({ key: id, field: "name", message: t("tbl.err.missingRow", { key: id }) });
        } else {
          toDelete.push(id);
        }
      }
      if (toDelete.length > 0) deleteObjectsInPlace(draft, [], toDelete);
    }
  },
};
