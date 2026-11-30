// Assigning a material, frame section or area section from the Model Explorer: its Assign item, or dragging the
// row onto the view. Both assign it to the selected members (or areas); a drop with nothing of that kind selected
// assigns it to the object under the drop point.

import { t } from "../i18n";
import { assignArea } from "../model/areaOps";
import { assignFrame } from "../model/ops";
import type { Id } from "../model/types";
import type { PickRef } from "../scene/types";
import { useStore } from "../state/store";

export interface PropertyDrag {
  kind: "material" | "section" | "areaSection";
  id: Id;
}

/** The data type a dragged property row carries. */
export const PROPERTY_MIME = "application/x-osab-property";

/** The objects a property goes to: the selected ones of its kind, else the object `at` (a drop point). */
export function assignTargets(p: PropertyDrag, at?: PickRef | null): Id[] {
  const sel = useStore.getState().selection;
  if (p.kind === "areaSection") return sel.areas.length ? sel.areas : at?.kind === "area" ? [at.id] : [];
  return sel.frames.length ? sel.frames : at?.kind === "frame" ? [at.id] : [];
}

/** Assigns `p` to its targets and says so (or says what to select). */
export function assignProperty(p: PropertyDrag, at?: PickRef | null) {
  const s = useStore.getState();
  const ids = assignTargets(p, at);
  if (!ids.length) return s.notify(t(p.kind === "areaSection" ? "msg.assignNoAreas" : "msg.assignNoMembers", { id: p.id }), "error");
  const ok = s.edit((m) => (p.kind === "areaSection" ? assignArea(m, ids, { section: p.id }) : assignFrame(m, ids, { [p.kind]: p.id })));
  if (ok) s.notify(t("msg.assigned", { id: p.id, n: ids.length }));
}
