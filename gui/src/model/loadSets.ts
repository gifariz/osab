// Shell load sets: named lists of downward pressures by load pattern (Define > Shell Load Sets); areas name one
// (Assign > Shell Load Set) and get its pressures in those patterns (the solver adds them as area loads, -Z).

import { t } from "../i18n";
import { EditError, checkNewId } from "./ops";
import type { Id, Model, ShellLoadSet } from "./types";

const clone = <T>(x: T): T => structuredClone(x);

/** Adds a load set or changes one (renaming it renames it on its areas). */
export function upsertLoadSet(m: Model, oldId: Id | null, set: ShellLoadSet): Model {
  const id = set.id.trim();
  checkNewId((m.shell_load_sets ?? []).map((s) => s.id), oldId, id, "loadSet");
  const seen = new Set<Id>();
  for (const l of set.loads) {
    if (!m.load_patterns.some((p) => p.id === l.pattern)) throw new EditError(t("err.unknownPattern", { id: l.pattern }));
    if (!Number.isFinite(l.q)) throw new EditError(t("err.loadSetValue"));
    if (seen.has(l.pattern)) throw new EditError(t("err.loadSetTwice", { id: l.pattern }));
    seen.add(l.pattern);
  }
  const model = clone(m);
  const clean: ShellLoadSet = { id, loads: set.loads.filter((l) => l.q !== 0).map((l) => ({ pattern: l.pattern, q: l.q })) };
  const list = model.shell_load_sets ?? [];
  const i = oldId === null ? -1 : list.findIndex((s) => s.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  model.shell_load_sets = list;
  if (oldId !== null && oldId !== id) for (const a of model.areas) if (a.load_set === oldId) a.load_set = id;
  return model;
}

/** Deletes a load set (refused while areas use it). */
export function deleteLoadSet(m: Model, id: Id): Model {
  const users = m.areas.filter((a) => a.load_set === id).map((a) => a.id);
  if (users.length) throw new EditError(t("err.loadSetInUse", { id, n: users.length }));
  const model = clone(m);
  model.shell_load_sets = (model.shell_load_sets ?? []).filter((s) => s.id !== id);
  if (!model.shell_load_sets.length) delete model.shell_load_sets;
  return model;
}

/** Gives the areas a load set (null: none); openings get none. */
export function assignLoadSet(m: Model, areas: Id[], id: Id | null): Model {
  if (id !== null && !(m.shell_load_sets ?? []).some((s) => s.id === id)) throw new EditError(t("err.unknownLoadSet", { id }));
  const set = new Set(areas);
  const model = clone(m);
  for (const a of model.areas) {
    if (!set.has(a.id) || a.opening) continue;
    if (id === null) delete a.load_set;
    else a.load_set = id;
  }
  return model;
}

/** A pattern's pressures from load sets, by area: what the solver adds as its area loads (`q` downward). */
export function setLoadsOf(m: Model, pattern: Id): { area: Id; set: Id; q: number }[] {
  const sets = new Map((m.shell_load_sets ?? []).map((s) => [s.id, s]));
  const out: { area: Id; set: Id; q: number }[] = [];
  for (const a of m.areas) {
    if (!a.load_set || a.opening) continue;
    const l = sets.get(a.load_set)?.loads.find((x) => x.pattern === pattern);
    if (l && l.q !== 0) out.push({ area: a.id, set: a.load_set, q: l.q });
  }
  return out;
}
