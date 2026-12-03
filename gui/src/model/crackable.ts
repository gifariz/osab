// Which areas can crack in cracked load cases: the engine's rule (`elements` in engine/src/cracked_floors/elements.rs), for the
// Floor Cracking window to say how many of the selected areas cannot.

import { areaType } from "./objectTypes";
import type { Area, Model } from "./types";

/**
 * Whether an area can crack: a floor (horizontal within the floor angle limit) of a Shell-Thin or Shell-Thick
 * section, not Stiff and not a deck, of a concrete material (or one of no type) with f'c. Walls, membranes, decks,
 * Stiff areas, openings, null areas and steel or other materials never crack.
 */
export function canCrack(m: Model, a: Area): boolean {
  const sec = m.area_sections.find((s) => s.id === a.section);
  if (!sec || (sec.type !== "shell-thin" && sec.type !== "shell-thick") || sec.slab_type === "stiff" || sec.deck) return false;
  const mat = m.materials.find((x) => x.id === sec.material);
  if (!mat || mat.type === "steel" || mat.type === "other" || !(mat.fc && mat.fc > 0)) return false;
  return areaType(m, a) === "floor";
}
