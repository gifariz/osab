import { mergeFrames } from "../model/frameMerge";
import { deleteObjects, moveNode } from "../model/ops";
import { removeStoredMeshes, storeMeshes } from "../model/storedMesh";
import type { Id, Model, UserMesh, Vec3 } from "../model/types";
import { selectionCount, useStore } from "../state/store";
import { defineCommand } from "./command";

const get = () => useStore.getState();

export const deleteSelection = defineCommand("analysis", (edit) => {
  const { selection } = get();
  if (!selectionCount(selection)) return;
  edit((m) => deleteObjects(m, selection.nodes, selection.frames, selection.links, selection.areas), false);
});

/**
 * Edit > Merge Frames: silent (no window, no message); the frames it makes and the selected frames left as they
 * were are selected.
 */
export const mergeSelectedFrames = defineCommand("analysis", (edit) => {
  let ids: string[] = [];
  let merged = 0;
  edit((m) => {
    const r = mergeFrames(m, get().selection.frames);
    ids = r.ids;
    merged = r.merged;
    return r.model;
  });
  if (merged) get().select(ids.map((id) => ({ kind: "frame" as const, id })), "replace");
});

export const removeSelectedStoredMeshes = defineCommand("analysis", (edit) =>
  edit((m) => removeStoredMeshes(m, get().selection.areas)),
);

export const storeAreaMeshes = defineCommand("analysis", (edit, meshes: Map<Id, UserMesh>) =>
  edit((m) => storeMeshes(m, meshes)),
);

export const moveJointPosition = defineCommand("analysis", (edit, id: Id, p: Vec3): Model | null => {
  return edit((m) => moveNode(m, id, p)) ? get().model : null;
});

export const applyJointOrientation = defineCommand("display", (edit, model: Model) =>
  edit(() => model, undefined, { undo: false, markDirty: false }),
);
