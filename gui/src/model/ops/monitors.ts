// Edits of the monitors: add, edit and delete, each checked as the solver
// checks the model (`monitorProblem`), names unique among the monitors.

import { message } from "../messages";
import { monitorProblem, readMonitor } from "../monitors";
import type { Id, Model, Monitor } from "../types";
import { EditError, checkNewId, clone } from "./shared";

/** The monitors' names. */
export const monitorIds = (m: Pick<Model, "monitors">): Id[] => (m.monitors ?? []).map((x) => x.id);

/** Adds (`oldId` null, at the end) or edits a monitor; refused when its measure is not right in this model. */
export function setMonitor(m: Model, oldId: Id | null, mon: Monitor): Model {
  const id = String(mon.id ?? "").trim();
  const ids = monitorIds(m);
  checkNewId(ids, oldId, id, "monitor");
  if (oldId !== null && !ids.includes(oldId)) throw new EditError("err.unknownMonitor", { id: oldId });
  const clean = readMonitor({ ...mon, id });
  const p = monitorProblem(m, clean);
  if (p) throw new EditError("err.monitor", { id, problem: message(p.key, p.params) });
  const model = clone(m);
  const list = [...(model.monitors ?? [])];
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.monitors = list;
  // A renamed monitor follows into the cases it controls.
  if (oldId !== null && oldId !== id) {
    for (const c of model.load_cases) if (c.nonlinear?.control?.monitor === oldId) c.nonlinear.control.monitor = id;
    for (const c of model.history_cases ?? []) {
      const peaks = c.output?.snapshots?.at_peak_of;
      if (peaks) c.output!.snapshots!.at_peak_of = peaks.map((x) => (x === oldId ? id : x));
    }
  }
  return model;
}

/** Deletes a monitor; the last one gone leaves no `monitors` field. */
export function deleteMonitor(m: Model, id: Id): Model {
  if (!monitorIds(m).includes(id)) throw new EditError("err.unknownMonitor", { id });
  const users = [...m.load_cases.filter((c) => c.nonlinear?.control?.monitor === id), ...(m.history_cases ?? []).filter((c) => c.output?.snapshots?.at_peak_of?.includes(id))].map((c) => c.id);
  if (users.length) throw new EditError("err.monitorInUse", { id, list: users.join(", ") });
  const model = clone(m);
  const list = (model.monitors ?? []).filter((x) => x.id !== id);
  if (list.length) model.monitors = list;
  else delete model.monitors;
  return model;
}
