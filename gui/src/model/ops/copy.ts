import { message } from "../messages";
import type { Id, Model } from "../types";
import { caseAndComboIds } from "./cases";
import { EditError, clone } from "./shared";

/** A name not used yet: "NAME-copy", then "NAME-copy2", "NAME-copy3", … */
export function copyName(existing: Id[], id: Id): Id {
  const used = new Set(existing);
  let name = `${id}-copy`;
  for (let k = 2; used.has(name); k++) name = `${id}-copy${k}`;
  return name;
}

export type DefinitionKind = "material" | "section" | "areaSection" | "pattern" | "case" | "combo";

/** Duplicates a material, section, area section, load pattern (with all its loads) or load case. Returns the new id. */
export function copyDefinition(m: Model, kind: DefinitionKind, id: Id): { model: Model; id: Id } {
  const model = clone(m);
  const lists: Record<DefinitionKind, { id: Id }[]> = {
    material: model.materials,
    section: model.sections,
    areaSection: model.area_sections,
    pattern: model.load_patterns,
    case: model.load_cases,
    combo: model.load_combinations,
  };
  const list = lists[kind];
  const src = list.find((x) => x.id === id);
  if (!src) throw new EditError("err.unknownDefinition", { what: message(`err.what.${kind}`), id });
  const copy = { ...clone(src), id: copyName(kind === "case" || kind === "combo" ? caseAndComboIds(model) : list.map((x) => x.id), id) };
  list.splice(list.indexOf(src) + 1, 0, copy);
  const shape = kind === "section" ? model.gui?.sectionShapes?.[id] : undefined;
  if (shape) model.gui!.sectionShapes![copy.id] = clone(shape);
  return { model, id: copy.id };
}
