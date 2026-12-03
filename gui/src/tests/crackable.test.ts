// Which areas can crack (the solver's rule): the Floor Cracking window counts the selected areas that cannot
// (walk-through item 14: a story of membrane floors took the choice without a word).

import { describe, expect, it } from "vitest";

import { t } from "../i18n";
import { canCrack } from "../model/crackable";
import { newModel } from "../model/ops";
import type { Area, AreaSection, Model } from "../model/types";

function model(): Model {
  const m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
  const concrete = m.materials.find((x) => x.type === "concrete")!;
  const steel = m.materials.find((x) => x.type === "steel")!;
  const sections: AreaSection[] = [
    ...m.area_sections,
    { id: "Mem", type: "membrane", material: concrete.id, thickness: 0.2, property_type: "slab" },
    { id: "Stiff", type: "shell-thin", material: concrete.id, thickness: 0.2, property_type: "slab", slab_type: "stiff" },
    { id: "Thick", type: "shell-thick", material: concrete.id, thickness: 0.3, property_type: "slab" },
    { id: "SteelPlate", type: "shell-thin", material: steel.id, thickness: 0.02, property_type: "slab" },
  ];
  const nodes = [
    { id: "f1", x: 0, y: 0, z: 4 }, { id: "f2", x: 6, y: 0, z: 4 }, { id: "f3", x: 6, y: 6, z: 4 }, { id: "f4", x: 0, y: 6, z: 4 },
    { id: "w1", x: 0, y: 0, z: 0 }, { id: "w2", x: 6, y: 0, z: 0 },
  ];
  const floor = (id: string, section: string): Area => ({ id, nodes: ["f1", "f2", "f3", "f4"], section });
  return {
    ...m,
    nodes,
    area_sections: sections,
    areas: [
      floor("SLAB", "Slab1"), floor("THICK", "Thick"), floor("MEM", "Mem"), floor("DECK", "Deck1"), floor("STIFF", "Stiff"), floor("STEEL", "SteelPlate"),
      { id: "WALL", nodes: ["w1", "w2", "f2", "f1"], section: "Slab1" },
    ],
  };
}

describe("areas that can crack", () => {
  it("floors of Shell-Thin or Shell-Thick concrete with f'c only; walls, membranes, decks, Stiff areas and steel never", () => {
    const m = model();
    const can = Object.fromEntries(m.areas.map((a) => [a.id, canCrack(m, a)]));
    expect(can).toEqual({ SLAB: true, THICK: true, MEM: false, DECK: false, STIFF: false, STEEL: false, WALL: false });
    // Concrete without f'c: its floors keep their stiffness (the run says so).
    const noFc = { ...m, materials: m.materials.map((x) => (x.type === "concrete" ? { ...x, fc: undefined } : x)) };
    expect(canCrack(noFc, noFc.areas[0])).toBe(false);
  });

  it("the window's hint names membranes and its count line says how many of the selected cannot crack", () => {
    expect(t("fc.hint")).toContain("Walls, decks, membranes and Stiff areas never crack");
    expect(t("fc.cannot", { n: 22, total: 22 })).toBe("22 of the 22 selected areas cannot crack: walls, decks, membranes, Stiff areas, or a material other than concrete with f'c.");
  });
});
