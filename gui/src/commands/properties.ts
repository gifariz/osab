import { assignArea } from "../model/areaOps";
import { pos } from "../model/geometry";
import { assignLoadSet } from "../model/loadSets";
import { assignFrame, moveNodes, setAreaCracking, setDiaphragm, setInMesh, setLinkProperty, setRestraints, setSpecial } from "../model/ops";
import { assignAreaSpring, assignLineSpring } from "../model/springs";
import type { Id } from "../model/types";
import { assignWallLabel, type WallKind } from "../model/wallLabels";
import { defineCommand } from "./command";

export const assignObjectWallLabel = defineCommand("analysis",
  (edit, k: WallKind, v: Id | null, objects: { frames?: Id[]; areas?: Id[] }) =>
    edit((m) => assignWallLabel(m, k, v, objects)),
);

export const assignObjectDiaphragm = defineCommand("analysis", (edit, nodes: Id[], areas: Id[], v: Id | null) =>
  edit((m) => setDiaphragm(m, nodes, areas, v)),
);

export const setJointCoordinate = defineCommand("analysis",
  (edit, ids: Id[], axis: 0 | 1 | 2, v: number) =>
    edit((m) => moveNodes(m, ids, (n) => {
      const p = pos(n);
      p[axis] = v;
      return p;
    })),
);

export const assignJointRestraints = defineCommand("analysis", (edit, ids: Id[], flags: boolean[]) =>
  edit((m) => setRestraints(m, ids, flags)),
);

export const setObjectsInMesh = defineCommand("analysis", (edit, nodes: Id[], frames: Id[], v: boolean) =>
  edit((m) => setInMesh(m, nodes, frames, v)),
);

export const setSpecialJoints = defineCommand("analysis", (edit, ids: Id[], v: boolean) =>
  edit((m) => setSpecial(m, ids, v)),
);

export const assignLinkProperty = defineCommand("analysis", (edit, ids: Id[], v: Id | null, angle?: number) =>
  edit((m) => setLinkProperty(m, ids, v, angle)),
);

export const assignFrameSection = defineCommand("analysis", (edit, ids: Id[], v: Id | null, material: Id) =>
  edit((m) =>
    assignFrame(
      m,
      ids,
      v
        ? {
            section: v,
            ...(material ? {} : { material: m.materials[0]?.id ?? "" }),
          }
        : { section: "" },
    ),
  ),
);

export const assignFrameProperties = defineCommand("analysis", (edit, ids: Id[], patch: Parameters<typeof assignFrame>[2]) =>
  edit((m) => assignFrame(m, ids, patch)),
);

export const assignFrameSpring = defineCommand("analysis", (edit, ids: Id[], v: Id | null) =>
  edit((m) => assignLineSpring(m, ids, v)),
);

export const assignAreaProperties = defineCommand("analysis", (edit, ids: Id[], patch: Parameters<typeof assignArea>[2]) =>
  edit((m) => assignArea(m, ids, patch)),
);

export const assignShellSpring = defineCommand("analysis", (edit, ids: Id[], v: Id | null) =>
  edit((m) => assignAreaSpring(m, ids, v)),
);

export const setFloorCracking = defineCommand("analysis", (edit, ids: Id[], v: boolean) =>
  edit((m) => setAreaCracking(m, ids, v)),
);

export const assignShellLoadSet = defineCommand("analysis", (edit, ids: Id[], v: Id | null) =>
  edit((m) => assignLoadSet(m, ids, v)),
);
