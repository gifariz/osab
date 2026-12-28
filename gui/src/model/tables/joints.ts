// Editable table definition for Joints (name, X, Y, Z, diaphragm).

import { t } from "./helpers";
import type { Id, Model, ModelNode, Vec3 } from "../types";
import { addNodeInPlace, deleteObjectsInPlace, moveNodesInPlace, NodeSpatialIndex } from "../ops/objects";
import { DISCONNECT, setDiaphragmInPlace } from "../ops/settings";
import { EditError } from "../ops/shared";
import { renameObjectsInPlace } from "../relabel";
import { editErrorText, mergeRowValues, optText, reqNum, reqText } from "./helpers";
import type { TableChange, TableDef, TableError, TableRow } from "./types";

function rowFromNode(n: ModelNode): TableRow {
  return {
    key: n.id,
    values: {
      name: n.id,
      x: n.x,
      y: n.y,
      z: n.z,
      diaphragm: n.diaphragm ?? "",
    },
  };
}

export const jointsTableDef: TableDef = {
  id: "joints",
  keyField: "name",
  columns: [
    { field: "name", label: "col.joint", kind: "text", required: true },
    { field: "x", label: "X", kind: "number", quantity: "distance", required: true },
    { field: "y", label: "Y", kind: "number", quantity: "distance", required: true },
    { field: "z", label: "Z", kind: "number", quantity: "distance", required: true },
    {
      field: "diaphragm",
      label: "col.diaphragm",
      kind: "names",
      choices: (m) => ["", ...(m.diaphragms ?? []).map((d) => d.id), DISCONNECT],
    },
  ],
  rows: (model: Model) => model.nodes.map(rowFromNode),
  apply(draft: Model, change: TableChange, errors: TableError[]) {
    const byId = new Map<Id, ModelNode>(draft.nodes.map((n) => [n.id, n]));
    const validDiaphragms = new Set<string>([...(draft.diaphragms ?? []).map((d) => d.id), DISCONNECT]);

    const moves = new Map<Id, Vec3>();
    const moveKeys: Id[] = [];
    const diaphragmByGroup = new Map<string, Id[]>(); // "" means clear
    const renames = new Map<Id, Id>();

    // 1. Parse all `set` items.
    for (const item of change.set) {
      const orig = byId.get(item.key);
      if (!orig) {
        errors.push({ key: item.key, field: "name", message: t("tbl.err.missingRow", { key: item.key }) });
        continue;
      }
      const merged = mergeRowValues(rowFromNode(orig).values, item.values);
      const start = errors.length;
      const newId = reqText(merged.name, item.key, "name", errors);
      const x = reqNum(merged.x, item.key, "x", errors);
      const y = reqNum(merged.y, item.key, "y", errors);
      const z = reqNum(merged.z, item.key, "z", errors);
      const diaph = optText(merged.diaphragm);
      if (diaph !== undefined && !validDiaphragms.has(diaph)) {
        errors.push({ key: item.key, field: "diaphragm", message: editErrorText(new EditError("err.diaphragmUnknown", { id: diaph })) });
      }
      if (errors.length > start || newId === null || x === null || y === null || z === null) continue;

      if (x !== orig.x || y !== orig.y || z !== orig.z) {
        moves.set(item.key, [x, y, z]);
        moveKeys.push(item.key);
      }
      if ("diaphragm" in item.values) {
        const k = diaph ?? "";
        const list = diaphragmByGroup.get(k);
        if (list) list.push(item.key);
        else diaphragmByGroup.set(k, [item.key]);
      }
      if (newId !== item.key) renames.set(item.key, newId);
    }

    // 2. Apply coordinate moves together (single spatial index check).
    if (moveKeys.length > 0) {
      try {
        moveNodesInPlace(draft, moveKeys, (n) => moves.get(n.id)!);
      } catch (err) {
        const key = moveKeys[0] ?? "";
        errors.push({ key, field: "x", message: editErrorText(err) });
      }
    }

    // 3. Apply diaphragm updates.
    for (const [d, ids] of diaphragmByGroup) {
      try {
        setDiaphragmInPlace(draft, ids, [], d === "" ? null : d);
      } catch (err) {
        for (const id of ids) errors.push({ key: id, field: "diaphragm", message: editErrorText(err) });
      }
    }

    // 4. Validate and apply renames (simultaneous Map handles A <-> B swaps natively).
    const removeSet = new Set<Id>(change.remove);
    if (renames.size > 0) {
      // Check collisions against final IDs of all non-removed nodes.
      const finalUsed = new Map<Id, Id>();
      let dupFound = false;
      for (const n of draft.nodes) {
        if (removeSet.has(n.id)) continue;
        const target = renames.get(n.id) ?? n.id;
        if (finalUsed.has(target)) {
          const offender = renames.has(n.id) ? n.id : finalUsed.get(target)!;
          errors.push({ key: offender, field: "name", message: t("err.nameExists", { what: t("col.joint"), id: target }) });
          dupFound = true;
        } else {
          finalUsed.set(target, n.id);
        }
      }
      if (!dupFound) {
        renameObjectsInPlace(draft, {
          nodes: renames,
          frames: new Map(),
          links: new Map(),
          areas: new Map(),
        });
      }
    }

    // 5. Apply additions.
    if (change.add.length > 0) {
      const existingIds = new Set<Id>(draft.nodes.map((n) => n.id));
      const spatial = new NodeSpatialIndex(draft.nodes);
      for (let i = 0; i < change.add.length; i++) {
        const addKey = `add:${i}`;
        const row = change.add[i];
        const start = errors.length;
        const id = reqText(row.name, addKey, "name", errors);
        const x = reqNum(row.x, addKey, "x", errors);
        const y = reqNum(row.y, addKey, "y", errors);
        const z = reqNum(row.z, addKey, "z", errors);
        const diaph = optText(row.diaphragm);
        if (diaph !== undefined && !validDiaphragms.has(diaph)) {
          errors.push({ key: addKey, field: "diaphragm", message: editErrorText(new EditError("err.diaphragmUnknown", { id: diaph })) });
        }
        if (errors.length > start || id === null || x === null || y === null || z === null) continue;
        if (existingIds.has(id)) {
          errors.push({ key: addKey, field: "name", message: t("err.nameExists", { what: t("col.joint"), id }) });
          continue;
        }
        const res = addNodeInPlace(draft, [x, y, z], { free: true, id, index: spatial });
        if (!res.created) {
          errors.push({ key: addKey, field: "x", message: editErrorText(new EditError("err.jointAtPoint", { id: res.id })) });
          continue;
        }
        existingIds.add(id);
        if ("diaphragm" in row) {
          const added = draft.nodes[draft.nodes.length - 1];
          if (diaph) added.diaphragm = diaph;
          else delete added.diaphragm;
        }
      }
    }

    // 6. Apply deletions last.
    if (change.remove.length > 0) {
      const currentIds = new Set<Id>(draft.nodes.map((n) => n.id));
      const toDelete: Id[] = [];
      for (const id of change.remove) {
        if (!currentIds.has(id)) {
          errors.push({ key: id, field: "name", message: t("tbl.err.missingRow", { key: id }) });
        } else {
          toDelete.push(id);
        }
      }
      if (toDelete.length > 0) deleteObjectsInPlace(draft, toDelete, []);
    }
  },
};
